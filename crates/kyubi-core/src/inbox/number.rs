// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of a room, which never disagrees with the inbox (D1240).
//!
//! Component 205 of [verification.md](../../../../docs/verification.md),
//! properties HN-1 to HN-4. matrix-sdk counts a room's unread messages without
//! the replies in its threads where the account's client keeps threads apart,
//! and counts as mentions only what the push rules highlight. The inbox lists
//! what was heard and notifies. So a room could have an entry and no number. Here
//! the two are put together:
//!
//! - [`heard`]: what an account has heard in a room and not read;
//! - [`room_number`]: the room's dot and number, from what its account counts
//!   and what it has heard.
#[cfg(verus_only)]
use crate::levels::spec_level_marks;
use crate::levels::{Level, level_marks};
use crate::thread_rules::RoomBadge;
use vstd::prelude::*;

use super::Note;
#[cfg(verus_only)]
use super::{InboxRoom, spec_notifies, spec_place_of, spec_unread};

verus! {

/// Unread messages that an account has heard, in a part of a room, each in one
/// of the three.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Waits {
    /// Mentions.
    pub mentions: u64,
    /// The others that notify in a room that is set to mentions alone too
    /// ([`Note::loud`]): those that a push rule of the user's own names, or
    /// replies in a thread that the user follows. No count of mentions holds them.
    pub named: u64,
    /// The rest, which notify at `all` alone.
    pub ordinary: u64,
}

/// What an account has heard in a room and not read.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Heard {
    /// Outside of its threads, and in them where the account's client does not
    /// keep them apart: what the room's own count holds too.
    pub main: Waits,
    /// In its threads, where the client keeps them apart.
    pub threads: Waits,
}

/// Nothing heard.
pub const NOTHING_HEARD: Heard = Heard {
    main: Waits { mentions: 0, named: 0, ordinary: 0 },
    threads: Waits { mentions: 0, named: 0, ordinary: 0 },
};

/// HN-1. Whether a message waits in a room: it is of that room, unread, and no
/// entry that stands (IB-37), which is not of a message.
pub open spec fn spec_waits(note: Note, room: u64) -> bool {
    note.room == room && !note.done && !note.stands
}

/// HN-1. How many of the first `n` messages `which` holds for.
pub closed spec fn spec_how_many(notes: Seq<Note>, which: spec_fn(Note) -> bool, n: nat) -> nat
    decreases n,
{
    if n == 0 || n > notes.len() {
        0
    } else {
        spec_how_many(notes, which, (n - 1) as nat) + if which(notes[n - 1]) {
            1nat
        } else {
            0
        }
    }
}

/// HN-1. What waits among the first `n` messages in one part of a room.
pub closed spec fn spec_part_waits(
    w: Waits,
    notes: Seq<Note>,
    room: u64,
    apart: bool,
    n: nat,
) -> bool {
    let of = |note: Note| spec_waits(note, room) && note.thread is Some == apart;
    &&& w.mentions == spec_how_many(notes, |note: Note| of(note) && note.loud && note.mention, n)
    &&& w.named == spec_how_many(notes, |note: Note| of(note) && note.loud && !note.mention, n)
    &&& w.ordinary == spec_how_many(notes, |note: Note| of(note) && !note.loud, n)
}

/// HN-1. What was heard in a room, by the whole list.
pub closed spec fn spec_heard(h: Heard, notes: Seq<Note>, room: u64) -> bool {
    &&& spec_part_waits(h.main, notes, room, false, notes.len())
    &&& spec_part_waits(h.threads, notes, room, true, notes.len())
}

/// HN-1. All that waits in a part of a room.
pub open spec fn spec_all(w: Waits) -> int {
    w.mentions + w.named + w.ordinary
}

/// A sum as a `u64` holds it.
pub open spec fn spec_capped(sum: int) -> int {
    if sum > u64::MAX {
        u64::MAX as int
    } else {
        sum
    }
}

/// The larger of two.
pub open spec fn spec_larger(a: int, b: int) -> int {
    if a >= b {
        a
    } else {
        b
    }
}

/// HN-2. A room's number, however large. `badge` is what its account counts
/// outside of its threads, and holds what was heard there but for what may not
/// have been counted yet: so the larger of the two counts of the same messages
/// is taken, at `all` of every message, and else of the mentions, which are all
/// that the account tells apart; what it does not count there comes on top. In
/// threads it counts nothing. Until the level is known the count is read as at
/// `mentions`, and all that was heard waits, since an account reports nothing
/// that its level holds back.
pub open spec fn spec_number_of(level: Option<Level>, badge: RoomBadge, h: Heard) -> int {
    let mentions = spec_larger(badge.mentions as int, h.main.mentions as int);
    match level {
        Some(Level::Mute) => 0,
        Some(Level::All) => spec_larger(
            spec_larger(badge.count as int, badge.mentions as int),
            spec_all(h.main),
        ) + spec_all(h.threads),
        Some(Level::Mentions) | Some(Level::Quiet) => mentions + h.main.named + h.threads.mentions
            + h.threads.named,
        None => mentions + h.main.named + h.main.ordinary + spec_all(h.threads),
    }
}

/// HN-2. The mentions among it, counted alike.
pub open spec fn spec_mentions_of(level: Option<Level>, badge: RoomBadge, h: Heard) -> int {
    if level == Some(Level::Mute) {
        0
    } else {
        spec_larger(badge.mentions as int, h.main.mentions as int) + h.threads.mentions
    }
}

/// One of a list more: what is counted by `note`, one that waits.
fn with(w: Waits, note: &Note) -> (next: Waits)
    requires
        w.mentions < u64::MAX,
        w.named < u64::MAX,
        w.ordinary < u64::MAX,
    ensures
        next == if !note.loud {
            Waits { ordinary: (w.ordinary + 1) as u64, ..w }
        } else if note.mention {
            Waits { mentions: (w.mentions + 1) as u64, ..w }
        } else {
            Waits { named: (w.named + 1) as u64, ..w }
        },
{
    if !note.loud {
        Waits { ordinary: w.ordinary + 1, ..w }
    } else if note.mention {
        Waits { mentions: w.mentions + 1, ..w }
    } else {
        Waits { named: w.named + 1, ..w }
    }
}

/// Counts what an account has heard in `room` and not read. `notes` is what
/// that one account has heard, as [`super::note_added`] and
/// [`super::receipt_seen`] keep it.
///
/// HN-1: each message of the room that is not done, once: outside of threads
/// or in them, by [`Note::thread`]; and as a mention, as another loud one, or as
/// an ordinary one. The function has no precondition and never panics.
pub fn heard(notes: &[Note], room: u64) -> (h: Heard)
    ensures
        spec_heard(h, notes@, room),
        // HN-1. None that waits is passed over, and where none does nothing is
        // counted.
        forall|i: int|
            0 <= i < notes@.len() && spec_waits(#[trigger] notes@[i], room) ==> spec_counts_in(
                if notes@[i].thread is Some {
                    h.threads
                } else {
                    h.main
                },
                notes@[i],
            ),
        (forall|i: int| 0 <= i < notes@.len() ==> !spec_waits(#[trigger] notes@[i], room)) ==> h
            == NOTHING_HEARD,
{
    let mut h = NOTHING_HEARD;
    let mut at: usize = 0;
    while at < notes.len()
        invariant
            at <= notes@.len(),
            spec_part_waits(h.main, notes@, room, false, at as nat),
            spec_part_waits(h.threads, notes@, room, true, at as nat),
            h.main.mentions <= at,
            h.main.named <= at,
            h.main.ordinary <= at,
            h.threads.mentions <= at,
            h.threads.named <= at,
            h.threads.ordinary <= at,
            forall|i: int|
                0 <= i < at && spec_waits(#[trigger] notes@[i], room) ==> spec_counts_in(
                    if notes@[i].thread is Some {
                        h.threads
                    } else {
                        h.main
                    },
                    notes@[i],
                ),
            (forall|i: int| 0 <= i < at ==> !spec_waits(#[trigger] notes@[i], room)) ==> h
                == NOTHING_HEARD,
        decreases notes@.len() - at,
    {
        let note = &notes[at];
        if note.room == room && !note.done && !note.stands {
            if note.thread.is_some() {
                h = Heard { threads: with(h.threads, note), ..h };
            } else {
                h = Heard { main: with(h.main, note), ..h };
            }
            assert(spec_waits(notes@[at as int], room));
        }
        at += 1;
    }
    h
}

/// HN-1. Whether what waits in a part of a room has one like `note`.
pub open spec fn spec_counts_in(w: Waits, note: Note) -> bool {
    if !note.loud {
        w.ordinary > 0
    } else if note.mention {
        w.mentions > 0
    } else {
        w.named > 0
    }
}

/// The larger of two.
fn larger(a: u64, b: u64) -> (r: u64)
    ensures
        r == spec_larger(a as int, b as int),
{
    if a >= b {
        a
    } else {
        b
    }
}

/// All that waits in a part of a room, but for its mentions.
fn others(w: Waits) -> (n: u64)
    ensures
        n == spec_capped(w.named + w.ordinary),
{
    w.named.saturating_add(w.ordinary)
}

/// Decides the dot and the number that a room shows for an account. `badge` is
/// what the account counts in the room ([`crate::levels::notifying`]), and
/// `heard` is [`heard`]'s answer for it. `level` is `None` until the account has
/// told it.
///
/// HN-2: the number is what the account counts at the level, and never less
/// than what it has heard there; the messages that it has heard and does not
/// count come on top: what a push rule of the user's own names, in a room set to
/// mentions, and the replies in threads. HN-3: so a message that the inbox lists
/// as unread gives its room a number (`lemma_hn3_an_entry_has_a_number`), and a
/// muted room has none. The dot is there beside every number, and alone as
/// [`level_marks`] has it. The function has no precondition and never panics.
pub fn room_number(level: Option<Level>, badge: RoomBadge, heard: Heard) -> (shown: RoomBadge)
    ensures
        shown.count == spec_capped(spec_number_of(level, badge, heard)),
        shown.mentions == spec_capped(spec_mentions_of(level, badge, heard)),
        shown.count >= shown.mentions,
        shown.called <==> shown.mentions > 0,
        // HN-2. Nothing heard: the room's marks as its account counts (NL-4).
        heard == NOTHING_HEARD && level is Some ==> shown == spec_level_marks(level->0, badge),
        heard == NOTHING_HEARD && level is None ==> shown == spec_level_marks(
            Level::Mentions,
            badge,
        ),
        // HN-2. The dot is there wherever the count alone has it, and beside
        // every number.
        shown.unread <==> shown.count > 0 || spec_level_marks(
            if level is Some {
                level->0
            } else {
                Level::Mentions
            },
            badge,
        ).unread,
        // HN-3. What is loud has a number under every level but a mute, and
        // any message at `all`.
        level != Some(Level::Mute) && heard.main.mentions + heard.main.named
            + heard.threads.mentions + heard.threads.named > 0 ==> shown.count > 0,
        (level is None || level == Some(Level::All)) && spec_all(heard.main) + spec_all(
            heard.threads,
        ) > 0 ==> shown.count > 0,
        level == Some(Level::Mute) ==> !shown.unread && shown.count == 0,
{
    let read_as = match level {
        Some(level) => level,
        None => Level::Mentions,
    };
    let own = level_marks(read_as, badge);
    let (main, threads) = (heard.main, heard.threads);
    let here = larger(badge.mentions, main.mentions);
    let (count, mentions) = match level {
        Some(Level::Mute) => (0, 0),
        Some(Level::All) => (
            larger(own.count, main.mentions.saturating_add(others(main))).saturating_add(
                threads.mentions,
            ).saturating_add(others(threads)),
            here.saturating_add(threads.mentions),
        ),
        Some(Level::Mentions | Level::Quiet) => (
            here.saturating_add(main.named).saturating_add(threads.mentions).saturating_add(
                threads.named,
            ),
            here.saturating_add(threads.mentions),
        ),
        None => (
            here.saturating_add(others(main)).saturating_add(threads.mentions).saturating_add(
                others(threads),
            ),
            here.saturating_add(threads.mentions),
        ),
    };
    RoomBadge { unread: own.unread || count > 0, count, mentions, called: mentions > 0 }
}

/// HN-3. The inbox and the number agree: where the inbox has an unread message
/// of a room (IB-4), the room's number is above 0. `notes` is what the account
/// has heard, and `r` the place of the room, at level `level`, which no timed
/// mute holds for; while the level is not known the inbox lists all of it.
pub proof fn lemma_hn3_an_entry_has_a_number(
    rooms: Seq<InboxRoom>,
    notes: Seq<Note>,
    i: int,
    r: int,
    level: Option<Level>,
    badge: RoomBadge,
    h: Heard,
)
    requires
        spec_unread(rooms, notes, i),
        !notes[i].stands,
        spec_place_of(rooms, notes[i].account, notes[i].room, r),
        rooms[r].silenced == (level == Some(Level::Mute)),
        rooms[r].mentions_only == (level == Some(Level::Mentions) || level == Some(Level::Quiet)),
        spec_heard(h, notes, notes[i].room),
    ensures
        spec_number_of(level, badge, h) > 0,
{
    let room = notes[i].room;
    let q = choose|q: int| #[trigger]
        spec_place_of(rooms, notes[i].account, room, q) && spec_notifies(rooms[q], notes[i]);
    assert(q == r);
    let apart = notes[i].thread is Some;
    let of = |note: Note| spec_waits(note, room) && note.thread is Some == apart;
    let n = notes.len();
    if !notes[i].loud {
        lemma_one_is_counted(notes, |note: Note| of(note) && !note.loud, i, n);
    } else if notes[i].mention {
        lemma_one_is_counted(notes, |note: Note| of(note) && note.loud && note.mention, i, n);
    } else {
        lemma_one_is_counted(notes, |note: Note| of(note) && note.loud && !note.mention, i, n);
    }
}

/// HN-1. A message that `which` holds for is counted.
proof fn lemma_one_is_counted(notes: Seq<Note>, which: spec_fn(Note) -> bool, i: int, n: nat)
    requires
        0 <= i < n <= notes.len(),
        which(notes[i]),
    ensures
        spec_how_many(notes, which, n) > 0,
    decreases n,
{
    if i < n - 1 {
        lemma_one_is_counted(notes, which, i, (n - 1) as nat);
    }
}

/// HN-4. One message more that is heard never lowers a number, and raises it by
/// one at most; so reading one never raises it.
pub proof fn lemma_hn4_the_number_follows_what_waits(
    level: Option<Level>,
    badge: RoomBadge,
    less: Heard,
    more: Heard,
)
    requires
        more == (Heard {
            main: Waits { mentions: (less.main.mentions + 1) as u64, ..less.main },
            ..less
        }) && less.main.mentions < u64::MAX || more == (Heard {
            main: Waits { named: (less.main.named + 1) as u64, ..less.main },
            ..less
        }) && less.main.named < u64::MAX || more == (Heard {
            main: Waits { ordinary: (less.main.ordinary + 1) as u64, ..less.main },
            ..less
        }) && less.main.ordinary < u64::MAX || more == (Heard {
            threads: Waits { mentions: (less.threads.mentions + 1) as u64, ..less.threads },
            ..less
        }) && less.threads.mentions < u64::MAX || more == (Heard {
            threads: Waits { named: (less.threads.named + 1) as u64, ..less.threads },
            ..less
        }) && less.threads.named < u64::MAX || more == (Heard {
            threads: Waits { ordinary: (less.threads.ordinary + 1) as u64, ..less.threads },
            ..less
        }) && less.threads.ordinary < u64::MAX,
    ensures
        0 <= spec_number_of(level, badge, more) - spec_number_of(level, badge, less) <= 1,
        0 <= spec_mentions_of(level, badge, more) - spec_mentions_of(level, badge, less) <= 1,
{
}

/// HN-2 in values. A room with five unread messages of which one mentions the
/// user, heard as that mention, one with a word of the user's own and an ordinary
/// one; and in a thread a mention and an ordinary reply: 7 at `all`, 3 at
/// `mentions` and `quiet`, none at `mute`. A room whose account counts nothing
/// shows the reply alone. What was heard and is not counted yet counts once.
pub proof fn lemma_hn2_numbers_in_values()
    ensures
        ({
            let busy = RoomBadge { unread: true, count: 5, mentions: 1, called: true };
            let calm = RoomBadge { unread: false, count: 0, mentions: 0, called: false };
            let three = Waits { mentions: 1, named: 1, ordinary: 1 };
            let two = Waits { mentions: 1, named: 0, ordinary: 1 };
            let none = Waits { mentions: 0, named: 0, ordinary: 0 };
            let word = Waits { mentions: 0, named: 1, ordinary: 0 };
            let both = Heard { main: three, threads: two };
            &&& spec_number_of(Some(Level::All), busy, both) == 7
            &&& spec_mentions_of(Some(Level::All), busy, both) == 2
            &&& spec_number_of(Some(Level::Mentions), busy, both) == 3
            &&& spec_number_of(Some(Level::Quiet), busy, both) == 3
            &&& spec_number_of(Some(Level::Mute), busy, both) == 0
            &&& spec_number_of(Some(Level::Mentions), calm, Heard { main: none, threads: word })
                == 1
            &&& spec_mentions_of(Some(Level::Mentions), calm, Heard { main: none, threads: word })
                == 0
            &&& spec_number_of(Some(Level::All), calm, Heard { main: two, threads: none })
                == 2
            // Not known yet: the mentions counted, and all that was heard.
            &&& spec_number_of(None, busy, NOTHING_HEARD) == 1
            &&& spec_number_of(None, busy, Heard { main: three, threads: none }) == 3
        }),
{
}

} // verus!
