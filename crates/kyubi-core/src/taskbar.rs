// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What kyubi's icon in the taskbar shows, and when it flashes (D830, D831):
//! how many unread messages notify, over accounts and profiles; the badge
//! that makes of it; and the start and the end of a flash.
//!
//! Component 152 of [verification.md](../../../docs/verification.md),
//! properties TB-1 to TB-8. Whether any of it reaches the operating system
//! is [`crate::notify::delivery_of`]'s.
//!
//! - [`profile_total`]: a profile's rooms, each once;
//! - [`taskbar_total`]: the profiles together, for badge and window title;
//! - [`other_unread`]: whether anything else is unread, where that is to show;
//! - [`badge`] and [`overlay`]: what the icon shows, and the picture that
//!   Windows lays over it;
//! - [`attention_step`]: whether the icon asks for attention, step by step.
#[cfg(verus_only)]
use vstd::math::{max, min};
use vstd::prelude::*;

verus! {

/// `notifications.taskbar.badge`: what the icon shows of the total.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeStyle {
    /// The number.
    Number,
    /// A dot while there is anything.
    Dot,
    /// Nothing.
    Off,
}

/// `notifications.taskbar.badge_profiles`: which profiles the total is over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeProfiles {
    /// Every profile whose accounts run, shown or in the background.
    Active,
    /// Those that a window shows.
    Shown,
}

/// `notifications.taskbar.flash`: how the icon asks for attention.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlashStyle {
    /// A few flashes.
    Brief,
    /// Until kyubi is opened.
    UntilOpened,
    /// Not at all.
    Off,
}

/// What one account knows of one room it has joined.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomUnread {
    /// The room, as a number that is the same for every account of the
    /// profile that is in it.
    pub room: u64,
    /// The number the room shows for the account
    /// ([`crate::inbox::number::room_number`]): its unread messages that notify
    /// at its level, its threads' with them.
    pub count: u64,
    /// Whether a timed mute of the room or of its account holds.
    pub muted: bool,
}

/// One profile whose accounts run.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ProfileUnread {
    /// Whether a window shows it.
    pub shown: bool,
    /// Its [`profile_total`].
    pub total: u64,
    /// Whether any other message in it is unread and leaves a dot: one that
    /// does not notify, in a room that no timed mute holds for.
    pub unread: bool,
}

/// What the icon shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    /// Nothing.
    Nothing,
    /// A dot.
    Dot,
    /// This number, which is never 0.
    Count(u64),
}

/// The picture Windows lays over the icon, which has room for two
/// characters.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    /// None.
    Nothing,
    /// A dot.
    Dot,
    /// This digit, 1 to 9.
    Digit(u8),
    /// "9+".
    OverNine,
}

/// Whether the icon asks for attention, for all of kyubi's windows together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Attention {
    /// Whether a flash was started and not stopped since.
    pub(crate) asked: bool,
    /// The total that was reported last; 0 before the first.
    pub(crate) total: u64,
}

/// What happened that may start or end a flash.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlashEvent {
    /// A desktop notification was shown.
    Notified {
        /// Whether it is of a message that had none, not one that another
        /// account joined ([`crate::notify::NotifyAnswer::Merge`]).
        is_new: bool,
        /// Whether a window of kyubi is the active one.
        window_active: bool,
        /// `notifications.taskbar.flash`.
        style: FlashStyle,
    },
    /// A window of kyubi became the active one.
    Activated,
    /// The [`taskbar_total`] is this now, whether or not it changed.
    Total(u64),
}

/// What to do with the icon.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlashAct {
    /// Nothing.
    Nothing,
    /// Start a brief flash, also where one was started before.
    Brief,
    /// Start one that goes on until kyubi is opened.
    UntilOpened,
    /// Stop asking for attention.
    Stop,
}

/// TB-1. How many of a room's unread messages count for one account: the
/// number the room shows (HN-2), and none while a timed mute holds.
pub closed spec fn spec_counted(entry: RoomUnread) -> u64 {
    if entry.muted {
        0
    } else {
        entry.count
    }
}

/// TB-1. The largest count that one of the first `n` entries has for `room`;
/// 0 where none is of that room.
pub closed spec fn spec_most(rooms: Seq<RoomUnread>, room: u64, n: nat) -> int
    decreases n,
{
    if n == 0 || n > rooms.len() {
        0
    } else if rooms[n - 1].room == room {
        max(spec_most(rooms, room, (n - 1) as nat), spec_counted(rooms[n - 1]) as int)
    } else {
        spec_most(rooms, room, (n - 1) as nat)
    }
}

/// TB-1. Whether no entry before place `i` is of the same room.
pub closed spec fn spec_first_of_room(rooms: Seq<RoomUnread>, i: int) -> bool {
    forall|j: int| 0 <= j < i ==> (#[trigger] rooms[j]).room != rooms[i].room
}

/// TB-1. The rooms that the first `n` entries name, each once, by the largest
/// count that any entry has for it.
pub closed spec fn spec_rooms(rooms: Seq<RoomUnread>, n: nat) -> int
    decreases n,
{
    if n == 0 || n > rooms.len() {
        0
    } else {
        spec_rooms(rooms, (n - 1) as nat) + if spec_first_of_room(rooms, n - 1) {
            spec_most(rooms, rooms[n - 1].room, rooms.len())
        } else {
            0
        }
    }
}

/// TB-1. What a profile's rooms count together, however large.
pub closed spec fn spec_profile_total(rooms: Seq<RoomUnread>) -> int {
    spec_rooms(rooms, rooms.len())
}

/// TB-2. What the first `n` profiles count together, however large.
pub closed spec fn spec_taskbar_total(
    profiles: Seq<ProfileUnread>,
    which: BadgeProfiles,
    n: nat,
) -> int
    decreases n,
{
    if n == 0 || n > profiles.len() {
        0
    } else {
        spec_taskbar_total(profiles, which, (n - 1) as nat) + if which is Active || profiles[n
            - 1].shown {
            profiles[n - 1].total as int
        } else {
            0
        }
    }
}

/// TB-8. Whether the badge is over a profile.
pub open spec fn spec_over(profile: ProfileUnread, which: BadgeProfiles) -> bool {
    which is Active || profile.shown
}

/// TB-3, TB-8. What the icon shows of a total, where `other` says that
/// something else unread is to have its dot.
pub closed spec fn spec_badge(style: BadgeStyle, total: u64, other: bool) -> Badge {
    if total == 0 {
        if other && !(style is Off) {
            Badge::Dot
        } else {
            Badge::Nothing
        }
    } else {
        match style {
            BadgeStyle::Number => Badge::Count(total),
            BadgeStyle::Dot => Badge::Dot,
            BadgeStyle::Off => Badge::Nothing,
        }
    }
}

/// TB-4. The picture of a badge.
pub closed spec fn spec_overlay(badge: Badge) -> Overlay {
    match badge {
        Badge::Nothing => Overlay::Nothing,
        Badge::Dot => Overlay::Dot,
        Badge::Count(count) => if count == 0 {
            Overlay::Nothing
        } else if count < 10 {
            Overlay::Digit(count as u8)
        } else {
            Overlay::OverNine
        },
    }
}

impl Attention {
    /// Whether a flash was started and not stopped since.
    pub closed spec fn spec_asked(self) -> bool {
        self.asked
    }

    /// The total that was reported last.
    pub closed spec fn spec_total(self) -> u64 {
        self.total
    }

    /// The state kyubi starts in: no attention asked for, and nothing
    /// counted.
    pub fn unasked() -> (state: Attention)
        ensures
            !state.spec_asked(),
            state.spec_total() == 0,
    {
        Attention { asked: false, total: 0 }
    }
}

/// TB-5, TB-6. One step of the flash.
pub closed spec fn spec_step(state: Attention, event: FlashEvent) -> (Attention, FlashAct) {
    match event {
        FlashEvent::Notified { is_new, window_active, style } => if !is_new || window_active
            || style is Off {
            (state, FlashAct::Nothing)
        } else if style is Brief {
            (Attention { asked: true, ..state }, FlashAct::Brief)
        } else {
            (Attention { asked: true, ..state }, FlashAct::UntilOpened)
        },
        FlashEvent::Activated => (
            Attention { asked: false, ..state },
            if state.asked {
                FlashAct::Stop
            } else {
                FlashAct::Nothing
            },
        ),
        FlashEvent::Total(total) => if state.asked && state.total > 0 && total == 0 {
            (Attention { asked: false, total }, FlashAct::Stop)
        } else {
            (Attention { asked: state.asked, total }, FlashAct::Nothing)
        },
    }
}

/// TB-7. The state after a run of events from the start, and what each of
/// them was answered with.
pub closed spec fn spec_run(events: Seq<FlashEvent>) -> (Attention, Seq<FlashAct>)
    decreases events.len(),
{
    if events.len() == 0 {
        (Attention { asked: false, total: 0 }, Seq::empty())
    } else {
        let (state, acts) = spec_run(events.drop_last());
        let (next, act) = spec_step(state, events.last());
        (next, acts.push(act))
    }
}

/// TB-7. Whether an answer starts a flash.
pub open spec fn spec_starts(act: FlashAct) -> bool {
    act is Brief || act is UntilOpened
}

/// TB-7. Whether the last answer that was not `Nothing` started a flash.
pub open spec fn spec_pending(acts: Seq<FlashAct>) -> bool {
    exists|i: int|
        0 <= i < acts.len() && #[trigger] spec_starts(acts[i]) && forall|j: int|
            i < j < acts.len() ==> (#[trigger] acts[j]) is Nothing
}

/// Decides how many unread messages that notify a profile has. `rooms` has an
/// entry for each room that each of its accounts has joined, spaces and
/// invitations left out; an entry without unread messages may be left out too
/// (`lemma_tb1_what_counts_nothing_adds_nothing`).
///
/// TB-1: each room counts once, by the largest number of messages that notify
/// among its accounts. An account that muted the room, or is muted, for a time
/// counts none there. The sum is held at the largest a `u64` has. The body
/// looks for a room's other entries only where an entry counts something, so
/// that thousands of read rooms cost one pass. The function has no
/// precondition and never panics.
pub fn profile_total(rooms: &[RoomUnread]) -> (total: u64)
    ensures
        total as int == min(spec_profile_total(rooms@), u64::MAX as int),
        // TB-1. No room's number is lost.
        forall|i: int|
            0 <= i < rooms@.len() && !(#[trigger] rooms@[i]).muted ==> total >= rooms@[i].count,
        // TB-1. It is 0 exactly while nothing that notifies is unread.
        total == 0 <==> forall|i: int|
            0 <= i < rooms@.len() ==> (#[trigger] rooms@[i]).muted || rooms@[i].count == 0,
{
    let mut total: u64 = 0;
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            total as int == min(spec_profile_total(rooms@.take(at as int)), u64::MAX as int),
        decreases rooms.len() - at,
    {
        let count = counted(rooms[at]);
        if count > 0 {
            let most = most_before(rooms, at, rooms[at].room);
            total = total.saturating_add(count.saturating_sub(most));
        }
        proof {
            let before = rooms@.take(at as int);
            assert(rooms@.take(at + 1) =~= before.push(rooms@[at as int]));
            lemma_push(before, rooms@[at as int]);
            lemma_most_of_first(rooms@, before, rooms@[at as int].room, at as nat);
            lemma_most(before, rooms@[at as int].room, at as nat);
        }
        at += 1;
    }
    proof {
        assert(rooms@.take(at as int) =~= rooms@);
        lemma_total_bounds(rooms@);
        assert forall|i: int| 0 <= i < rooms@.len() && !(#[trigger] rooms@[i]).muted implies total
            >= rooms@[i].count by {
            assert(spec_counted(rooms@[i]) == rooms@[i].count);
        }
    }
    total
}

/// TB-1. How many messages one entry counts.
fn counted(entry: RoomUnread) -> (count: u64)
    ensures
        count == spec_counted(entry),
{
    if entry.muted {
        0
    } else {
        entry.count
    }
}

/// TB-1. The largest count that an entry before place `end` has for `room`.
fn most_before(rooms: &[RoomUnread], end: usize, room: u64) -> (most: u64)
    requires
        end <= rooms@.len(),
    ensures
        most == spec_most(rooms@, room, end as nat),
{
    let mut most: u64 = 0;
    let mut at: usize = 0;
    while at < end
        invariant
            at <= end <= rooms@.len(),
            most == spec_most(rooms@, room, at as nat),
        decreases end - at,
    {
        if rooms[at].room == room {
            let count = counted(rooms[at]);
            if count > most {
                most = count;
            }
        }
        at += 1;
    }
    most
}

/// Decides the total that the badge and the window's title show. `profiles`
/// has each profile whose accounts run once, with its [`profile_total`].
///
/// TB-2: the sum over all of them, or over those a window shows, held at the
/// largest a `u64` has. A room that two profiles are in counts in both. The
/// function has no precondition and never panics.
pub fn taskbar_total(profiles: &[ProfileUnread], which: BadgeProfiles) -> (total: u64)
    ensures
        total as int == min(spec_taskbar_total(profiles@, which, profiles@.len()), u64::MAX as int),
        // TB-2. No profile that counts is lost.
        forall|i: int|
            0 <= i < profiles@.len() && (which is Active || (#[trigger] profiles@[i]).shown)
                ==> total >= profiles@[i].total,
        // TB-2. It is 0 exactly while each of them has none.
        total == 0 <==> forall|i: int|
            0 <= i < profiles@.len() ==> (#[trigger] profiles@[i]).total == 0 || (which is Shown
                && !profiles@[i].shown),
{
    let mut total: u64 = 0;
    let mut at: usize = 0;
    while at < profiles.len()
        invariant
            at <= profiles@.len(),
            total as int == min(spec_taskbar_total(profiles@, which, at as nat), u64::MAX as int),
        decreases profiles.len() - at,
    {
        let counts = match which {
            BadgeProfiles::Active => true,
            BadgeProfiles::Shown => profiles[at].shown,
        };
        proof {}
        if counts {
            total = total.saturating_add(profiles[at].total);
        }
        at += 1;
    }
    proof {
        lemma_profiles(profiles@, which, profiles@.len());
    }
    total
}

/// Decides whether the icon has a dot for messages that are unread and do not
/// notify, for [`badge`]. `wanted` is the setting, `notifications.taskbar.badge_unread`.
///
/// TB-8: where it is wanted and one of the profiles that the badge is over has
/// such a message. The function has no precondition and never panics.
pub fn other_unread(profiles: &[ProfileUnread], which: BadgeProfiles, wanted: bool) -> (other: bool)
    ensures
        other <==> wanted && exists|i: int|
            0 <= i < profiles@.len() && (#[trigger] profiles@[i]).unread && spec_over(
                profiles@[i],
                which,
            ),
        !wanted ==> !other,
{
    if !wanted {
        return false;
    }
    let mut at: usize = 0;
    while at < profiles.len()
        invariant
            at <= profiles@.len(),
            wanted,
            forall|i: int|
                0 <= i < at ==> !((#[trigger] profiles@[i]).unread && spec_over(
                    profiles@[i],
                    which,
                )),
        decreases profiles.len() - at,
    {
        let over = match which {
            BadgeProfiles::Active => true,
            BadgeProfiles::Shown => profiles[at].shown,
        };
        if over && profiles[at].unread {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides what the icon shows of the [`taskbar_total`], and of
/// [`other_unread`].
///
/// TB-3: nothing with the badge off, and else the whole number or a dot where
/// there is one. TB-8: at 0 a dot for other unread messages where the user
/// wants it, and nothing without. The function has no precondition and never
/// panics.
pub fn badge(style: BadgeStyle, total: u64, other: bool) -> (shown: Badge)
    ensures
        shown == spec_badge(style, total, other),
        shown is Nothing <==> style is Off || total == 0 && !other,
        shown is Dot <==> total > 0 && style is Dot || total == 0 && other && !(style is Off),
        shown is Count <==> total > 0 && style is Number,
        shown is Count ==> shown->Count_0 == total,
{
    match style {
        BadgeStyle::Off => Badge::Nothing,
        _ if total == 0 => if other {
            Badge::Dot
        } else {
            Badge::Nothing
        },
        BadgeStyle::Number => Badge::Count(total),
        BadgeStyle::Dot => Badge::Dot,
    }
}

/// Decides the picture that Windows lays over the icon for a [`badge`].
///
/// TB-4: a number of one digit as it is, and a larger one as "9+". The
/// function has no precondition and never panics; for `Count(0)`, which
/// [`badge`] never answers, there is no picture.
pub fn overlay(badge: Badge) -> (picture: Overlay)
    ensures
        picture == spec_overlay(badge),
        badge is Nothing ==> picture is Nothing,
        badge is Dot <==> picture is Dot,
        // TB-4. The digit is the number, and is never 0.
        picture is Digit ==> 1 <= picture->Digit_0 <= 9 && badge == Badge::Count(
            picture->Digit_0 as u64,
        ),
        badge is Count && 1 <= badge->Count_0 <= 9 ==> picture is Digit,
        picture is OverNine <==> badge is Count && badge->Count_0 > 9,
{
    match badge {
        Badge::Nothing | Badge::Count(0) => Overlay::Nothing,
        Badge::Dot => Overlay::Dot,
        Badge::Count(count) => if count < 10 {
            #[expect(clippy::cast_possible_truncation, reason = "the count is below 10")]
            let digit = count as u8;
            Overlay::Digit(digit)
        } else {
            Overlay::OverNine
        },
    }
}

/// Decides what the icon does when something happened, and what to remember
/// of it. There is one state for all of kyubi's windows and profiles.
///
/// TB-5: a flash starts exactly for a new notification while no window of
/// kyubi is the active one and `notifications.taskbar.flash` is not off, also where
/// one was started before.
///
/// TB-6: it stops exactly where one was started and not stopped since, and
/// either a window becomes the active one or the total falls from above 0 to
/// 0. A notification comes before the count that its message raises, so a
/// total that was 0 and still is stops nothing. The function has no
/// precondition and never panics.
pub fn attention_step(state: Attention, event: FlashEvent) -> (answer: (Attention, FlashAct))
    ensures
        answer == spec_step(state, event),
        // TB-5. When one starts, and which.
        answer.1 is Brief <==> event == (FlashEvent::Notified {
            is_new: true,
            window_active: false,
            style: FlashStyle::Brief,
        }),
        answer.1 is UntilOpened <==> event == (FlashEvent::Notified {
            is_new: true,
            window_active: false,
            style: FlashStyle::UntilOpened,
        }),
        // TB-6. When it stops.
        answer.1 is Stop <==> state.spec_asked() && (event is Activated || (event
            == FlashEvent::Total(0) && state.spec_total() > 0)),
        // TB-6. What is remembered.
        answer.0.spec_asked() <==> spec_starts(answer.1) || (state.spec_asked() && !(
        answer.1 is Stop)),
        event is Total ==> answer.0.spec_total() == event->Total_0,
        !(event is Total) ==> answer.0.spec_total() == state.spec_total(),
{
    match event {
        FlashEvent::Notified { is_new, window_active, style } => {
            let act = if !is_new || window_active {
                FlashAct::Nothing
            } else {
                match style {
                    FlashStyle::Brief => FlashAct::Brief,
                    FlashStyle::UntilOpened => FlashAct::UntilOpened,
                    FlashStyle::Off => FlashAct::Nothing,
                }
            };
            let starts = !matches!(act, FlashAct::Nothing);
            (Attention { asked: state.asked || starts, total: state.total }, act)
        },
        FlashEvent::Activated => {
            let act = if state.asked {
                FlashAct::Stop
            } else {
                FlashAct::Nothing
            };
            (Attention { asked: false, total: state.total }, act)
        },
        FlashEvent::Total(total) => if state.asked && state.total > 0 && total == 0 {
            (Attention { asked: false, total }, FlashAct::Stop)
        } else {
            (Attention { asked: state.asked, total }, FlashAct::Nothing)
        },
    }
}

/// The most a room has among the first `n` entries depends on those alone.
proof fn lemma_most_of_first(a: Seq<RoomUnread>, b: Seq<RoomUnread>, room: u64, n: nat)
    requires
        n <= a.len(),
        n <= b.len(),
        forall|i: int| 0 <= i < n ==> #[trigger] a[i] == b[i],
    ensures
        spec_most(a, room, n) == spec_most(b, room, n),
    decreases n,
{
    if n > 0 {
        lemma_most_of_first(a, b, room, (n - 1) as nat);
    }
}

/// The most a room has among the first `n` entries is no less than any of
/// them counts for it, and is what one of them counts where it is not 0.
proof fn lemma_most(rooms: Seq<RoomUnread>, room: u64, n: nat)
    requires
        n <= rooms.len(),
    ensures
        0 <= spec_most(rooms, room, n),
        forall|i: int|
            0 <= i < n && (#[trigger] rooms[i]).room == room ==> spec_counted(rooms[i])
                <= spec_most(rooms, room, n),
        spec_most(rooms, room, n) > 0 ==> exists|i: int|
            0 <= i < n && (#[trigger] rooms[i]).room == room && spec_counted(rooms[i]) == spec_most(
                rooms,
                room,
                n,
            ),
    decreases n,
{
    if n > 0 {
        lemma_most(rooms, room, (n - 1) as nat);
    }
}

/// How much `entry` counts beyond the most its room has in `rooms`.
spec fn spec_gain(rooms: Seq<RoomUnread>, entry: RoomUnread) -> int {
    max(0, spec_counted(entry) - spec_most(rooms, entry.room, rooms.len()))
}

/// An entry pushed behind the others changes no answer about those before it,
/// and is itself the first of its room where none of them is of that room.
proof fn lemma_first_of_room_pushed(rooms: Seq<RoomUnread>, entry: RoomUnread, i: int)
    requires
        0 <= i <= rooms.len(),
    ensures
        i < rooms.len() ==> spec_first_of_room(rooms.push(entry), i) == spec_first_of_room(
            rooms,
            i,
        ),
        i == rooms.len() ==> spec_first_of_room(rooms.push(entry), i) == !exists|j: int|
            0 <= j < i && (#[trigger] rooms[j]).room == entry.room,
{
    let pushed = rooms.push(entry);
    assert forall|j: int| 0 <= j < rooms.len() implies #[trigger] rooms[j] == pushed[j] by {}
}

/// The sum over the first `n` places, with one entry pushed behind them all:
/// the gain comes in where the entry's room comes first.
proof fn lemma_rooms_pushed(rooms: Seq<RoomUnread>, entry: RoomUnread, n: nat)
    requires
        n <= rooms.len(),
    ensures
        spec_rooms(rooms.push(entry), n) == spec_rooms(rooms, n) + if exists|j: int|
            0 <= j < n && (#[trigger] rooms[j]).room == entry.room {
            spec_gain(rooms, entry)
        } else {
            0
        },
    decreases n,
{
    if n > 0 {
        let last = n - 1;
        let pushed = rooms.push(entry);
        lemma_rooms_pushed(rooms, entry, last as nat);
        lemma_first_of_room_pushed(rooms, entry, last);
        lemma_most_of_first(pushed, rooms, rooms[last].room, rooms.len());
    }
}

/// TB-1. What one more entry changes: its room's most rises to what it counts
/// where that is more, and the total by as much.
proof fn lemma_push(rooms: Seq<RoomUnread>, entry: RoomUnread)
    ensures
        spec_profile_total(rooms.push(entry)) == spec_profile_total(rooms) + spec_gain(
            rooms,
            entry,
        ),
        forall|room: u64| #[trigger]
            spec_most(rooms.push(entry), room, rooms.push(entry).len()) == if room == entry.room {
                max(spec_most(rooms, room, rooms.len()), spec_counted(entry) as int)
            } else {
                spec_most(rooms, room, rooms.len())
            },
{
    let pushed = rooms.push(entry);
    let n = rooms.len();
    assert forall|room: u64| #[trigger]
        spec_most(pushed, room, pushed.len()) == if room == entry.room {
            max(spec_most(rooms, room, n), spec_counted(entry) as int)
        } else {
            spec_most(rooms, room, n)
        } by {
        lemma_most_of_first(pushed, rooms, room, n);
    }
    lemma_rooms_pushed(rooms, entry, n);
    lemma_most(rooms, entry.room, n);
    lemma_first_of_room_pushed(rooms, entry, n as int);
}

/// TB-1. The total is no less than what any entry counts, and is 0 where none
/// counts anything.
proof fn lemma_total_bounds(rooms: Seq<RoomUnread>)
    ensures
        0 <= spec_profile_total(rooms),
        forall|i: int|
            0 <= i < rooms.len() ==> spec_counted(#[trigger] rooms[i]) <= spec_profile_total(rooms),
        (forall|i: int| 0 <= i < rooms.len() ==> spec_counted(#[trigger] rooms[i]) == 0)
            ==> spec_profile_total(rooms) == 0,
{
    lemma_total_over_most(rooms);
    assert forall|i: int| 0 <= i < rooms.len() implies spec_counted(#[trigger] rooms[i])
        <= spec_profile_total(rooms) by {
        lemma_most(rooms, rooms[i].room, rooms.len());
    }
}

/// TB-1. The total is no less than any room's most, and is 0 where no entry
/// counts anything.
proof fn lemma_total_over_most(rooms: Seq<RoomUnread>)
    ensures
        0 <= spec_profile_total(rooms),
        forall|room: u64| #[trigger]
            spec_most(rooms, room, rooms.len()) <= spec_profile_total(rooms),
        (forall|i: int| 0 <= i < rooms.len() ==> spec_counted(#[trigger] rooms[i]) == 0)
            ==> spec_profile_total(rooms) == 0,
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let before = rooms.drop_last();
        lemma_total_over_most(before);
        lemma_push(before, rooms.last());
        assert(before.push(rooms.last()) =~= rooms);
        lemma_most(before, rooms.last().room, before.len());
    }
}

/// TB-1. Entries of one room count together the most that one of them has.
proof fn lemma_one_room(rooms: Seq<RoomUnread>, room: u64)
    requires
        forall|i: int| 0 <= i < rooms.len() ==> (#[trigger] rooms[i]).room == room,
    ensures
        spec_profile_total(rooms) == spec_most(rooms, room, rooms.len()),
    decreases rooms.len(),
{
    if rooms.len() > 0 {
        let before = rooms.drop_last();
        lemma_one_room(before, room);
        lemma_push(before, rooms.last());
        assert(before.push(rooms.last()) =~= rooms);
    }
}

/// TB-1. An entry that counts nothing changes neither the total nor any
/// room's most, wherever it stands.
proof fn lemma_without(before: Seq<RoomUnread>, entry: RoomUnread, after: Seq<RoomUnread>)
    requires
        spec_counted(entry) == 0,
    ensures
        ({
            let with = before.push(entry) + after;
            let without = before + after;
            &&& spec_profile_total(with) == spec_profile_total(without)
            &&& forall|room: u64| #[trigger]
                spec_most(with, room, with.len()) == spec_most(without, room, without.len())
        }),
    decreases after.len(),
{
    if after.len() == 0 {
        lemma_push(before, entry);
        assert forall|room: u64| 0 <= #[trigger] spec_most(before, room, before.len()) by {
            lemma_most(before, room, before.len());
        }
    } else {
        let start = after.drop_last();
        lemma_without(before, entry, start);
        lemma_push(before.push(entry) + start, after.last());
        lemma_push(before + start, after.last());
        assert((before.push(entry) + start).push(after.last()) =~= before.push(entry) + after);
        assert((before + start).push(after.last()) =~= before + after);
    }
}

/// TB-2. The sum over the first `n` profiles is no less than any total in it,
/// and is 0 exactly where each of those is.
proof fn lemma_profiles(profiles: Seq<ProfileUnread>, which: BadgeProfiles, n: nat)
    requires
        n <= profiles.len(),
    ensures
        0 <= spec_taskbar_total(profiles, which, n),
        forall|i: int|
            0 <= i < n && (which is Active || (#[trigger] profiles[i]).shown) ==> profiles[i].total
                <= spec_taskbar_total(profiles, which, n),
        spec_taskbar_total(profiles, which, n) == 0 <==> forall|i: int|
            0 <= i < n ==> (#[trigger] profiles[i]).total == 0 || (which is Shown
                && !profiles[i].shown),
    decreases n,
{
    if n > 0 {
        lemma_profiles(profiles, which, (n - 1) as nat);
    }
}

/// TB-1 in values. A direct message that shows 3, a room that shows 2 and one
/// that shows 1, one with a dot alone, and one that shows 7 under a timed mute:
/// six.
pub proof fn lemma_tb1_a_profile_in_values()
    ensures
        ({
            let entry = |room: u64, count: u64, muted: bool| RoomUnread { room, count, muted };
            &&& spec_profile_total(
                seq![
                    entry(1, 3, false),
                    entry(2, 2, false),
                    entry(3, 1, false),
                    entry(4, 0, false),
                    entry(5, 7, true),
                ],
            )
                == 6
            // Two accounts in one room, both with its three messages.
            &&& spec_profile_total(seq![entry(1, 3, false), entry(1, 3, false)])
                == 3
            // An account that muted the room does not silence the other.
            &&& spec_profile_total(seq![entry(1, 5, true), entry(1, 1, false)]) == 1
            &&& spec_profile_total(seq![]) == 0
        }),
{
    let entry = |room: u64, count: u64, muted: bool| RoomUnread { room, count, muted };
    let none = Seq::<RoomUnread>::empty();
    let a = entry(1, 3, false);
    let b = entry(2, 2, false);
    let c = entry(3, 1, false);
    let d = entry(4, 0, false);
    let e = entry(5, 7, true);
    let g = entry(1, 5, true);
    let h = entry(1, 1, false);
    lemma_push(none, a);
    lemma_push(seq![a], b);
    lemma_push(seq![a].push(b), c);
    lemma_push(seq![a].push(b).push(c), d);
    lemma_push(seq![a].push(b).push(c).push(d), e);
    lemma_push(seq![a], a);
    lemma_push(none, g);
    lemma_push(seq![g], h);
    assert(seq![a, b, c, d, e] =~= seq![a].push(b).push(c).push(d).push(e));
    assert(seq![a, a] =~= seq![a].push(a));
    assert(seq![g, h] =~= seq![g].push(h));
}

/// TB-1. Two entries, whatever they are: the larger where they are of one
/// room, and else both, in either order.
pub proof fn lemma_tb1_two_entries(a: RoomUnread, b: RoomUnread)
    ensures
        a.room == b.room && spec_counted(a) >= spec_counted(b) ==> spec_profile_total(seq![a, b])
            == spec_counted(a) && spec_profile_total(seq![b, a]) == spec_counted(a),
        a.room != b.room ==> spec_profile_total(seq![a, b]) == spec_counted(a) + spec_counted(b),
{
    let none = Seq::<RoomUnread>::empty();
    lemma_push(none, a);
    lemma_push(seq![a], b);
    lemma_push(none, b);
    lemma_push(seq![b], a);
    assert(seq![a, b] =~= seq![a].push(b));
    assert(seq![b, a] =~= seq![b].push(a));
}

/// TB-1. Entries of one room alone are never added up: what they count
/// together, one of them counts.
pub proof fn lemma_tb1_one_room_counts_once(rooms: Seq<RoomUnread>)
    requires
        rooms.len() > 0,
        forall|i: int| 0 <= i < rooms.len() ==> (#[trigger] rooms[i]).room == rooms[0].room,
    ensures
        exists|i: int|
            0 <= i < rooms.len() && spec_profile_total(rooms) == spec_counted(#[trigger] rooms[i]),
{
    lemma_one_room(rooms, rooms[0].room);
    lemma_most(rooms, rooms[0].room, rooms.len());
}

/// TB-1. An entry of a room with nothing unread, or that is muted, may stand
/// anywhere or be left out.
pub proof fn lemma_tb1_what_counts_nothing_adds_nothing(
    before: Seq<RoomUnread>,
    entry: RoomUnread,
    after: Seq<RoomUnread>,
)
    requires
        entry.muted || entry.count == 0,
    ensures
        spec_profile_total(before.push(entry) + after) == spec_profile_total(before + after),
{
    lemma_without(before, entry, after);
}

/// TB-2 in values. The shown profile has two and one in the background three:
/// five over the active ones, two over the shown.
pub proof fn lemma_tb2_two_profiles_in_values()
    ensures
        ({
            let shown = ProfileUnread { shown: true, total: 2, unread: false };
            let behind = ProfileUnread { shown: false, total: 3, unread: false };
            &&& spec_taskbar_total(seq![shown, behind], BadgeProfiles::Active, 2) == 5
            &&& spec_taskbar_total(seq![shown, behind], BadgeProfiles::Shown, 2) == 2
            &&& spec_taskbar_total(seq![behind, shown], BadgeProfiles::Shown, 2) == 2
            &&& spec_taskbar_total(seq![shown, shown], BadgeProfiles::Shown, 2) == 4
            &&& spec_taskbar_total(seq![behind], BadgeProfiles::Shown, 1) == 0
        }),
{
    reveal_with_fuel(spec_taskbar_total, 3);
}

/// TB-3 and TB-4 in values.
pub proof fn lemma_tb4_the_badge_in_values()
    ensures
        spec_overlay(spec_badge(BadgeStyle::Number, 0, false)) is Nothing,
        spec_overlay(spec_badge(BadgeStyle::Number, 1, false)) == Overlay::Digit(1),
        spec_overlay(spec_badge(BadgeStyle::Number, 9, false)) == Overlay::Digit(9),
        spec_overlay(spec_badge(BadgeStyle::Number, 10, false)) is OverNine,
        spec_overlay(spec_badge(BadgeStyle::Number, 257, false)) is OverNine,
        spec_overlay(spec_badge(BadgeStyle::Dot, 0, false)) is Nothing,
        spec_overlay(spec_badge(BadgeStyle::Dot, 257, false)) is Dot,
        spec_overlay(spec_badge(BadgeStyle::Off, 257, false)) is Nothing,
        spec_badge(BadgeStyle::Number, 257, false) == Badge::Count(257),
        // TB-8. Other unread messages change nothing beside a number.
        spec_badge(BadgeStyle::Number, 257, true) == Badge::Count(257),
        spec_badge(BadgeStyle::Number, 0, true) is Dot,
        spec_badge(BadgeStyle::Dot, 0, true) is Dot,
        spec_badge(BadgeStyle::Off, 0, true) is Nothing,
{
}

/// TB-5 and TB-6 in values: runs of events from the start of kyubi.
pub proof fn lemma_tb6_flashes_in_values()
    ensures
        ({
            let notified = |is_new: bool, window_active: bool|
                FlashEvent::Notified { is_new, window_active, style: FlashStyle::Brief };
            let new = notified(true, false);
            let start = FlashAct::Brief;
            let none = FlashAct::Nothing;
            let stop = FlashAct::Stop;
            // The count is reported as 0 once more before it rises, and falls
            // when the message is read on another device.
            &&& spec_run(
                seq![new, FlashEvent::Total(0), FlashEvent::Total(1), FlashEvent::Total(0)],
            ).1 =~= seq![
                start,
                none,
                none,
                stop,
            ]
            // Of three unread messages one is read elsewhere; then the user
            // opens kyubi and reads the rest.
            &&& spec_run(
                seq![
                    FlashEvent::Total(2),
                    new,
                    FlashEvent::Total(3),
                    FlashEvent::Total(2),
                    FlashEvent::Activated,
                    FlashEvent::Total(0),
                ],
            ).1 =~= seq![
                none,
                start,
                none,
                none,
                stop,
                none,
            ]
            // Another account joins the notification, and a second message
            // comes.
            &&& spec_run(seq![new, notified(false, false), new]).1 =~= seq![
                start,
                none,
                start,
            ]
            // The user is there; and then turns away.
            &&& spec_run(
                seq![FlashEvent::Activated, notified(true, true), new, FlashEvent::Activated],
            ).1 =~= seq![none, none, start, stop]
        }),
{
    reveal_with_fuel(spec_run, 7);
}

/// TB-7. Over any run of events from the start of kyubi, what is remembered
/// is what the desktop was told: attention is asked for exactly while the last
/// answer that was not `Nothing` started a flash; and a stop is only ever
/// answered where that was so before it.
pub proof fn lemma_tb7_what_is_remembered_is_what_was_told(events: Seq<FlashEvent>)
    ensures
        ({
            let (state, acts) = spec_run(events);
            &&& acts.len() == events.len()
            &&& state.spec_asked() <==> spec_pending(acts)
            &&& forall|k: int|
                0 <= k < acts.len() && (#[trigger] acts[k]) is Stop ==> spec_pending(acts.take(k))
        }),
    decreases events.len(),
{
    if events.len() > 0 {
        let before = events.drop_last();
        lemma_tb7_what_is_remembered_is_what_was_told(before);
        let (state, acts) = spec_run(before);
        let act = spec_step(state, events.last()).1;
        lemma_pending_pushed(acts, act);
        let all = acts.push(act);
        assert forall|k: int|
            0 <= k < all.len() && (#[trigger] all[k]) is Stop implies spec_pending(all.take(k)) by {
            assert(all.take(k) =~= acts.take(k));
            if k == acts.len() {
                assert(acts.take(k) =~= acts);
            }
        }
    }
}

/// TB-7. What one more answer makes of the last that was not `Nothing`.
proof fn lemma_pending_pushed(acts: Seq<FlashAct>, act: FlashAct)
    ensures
        spec_pending(acts.push(act)) <==> spec_starts(act) || (act is Nothing && spec_pending(
            acts,
        )),
{
    let all = acts.push(act);
    let last = acts.len() as int;
    assert(all[last] == act);
    if act is Nothing && spec_pending(acts) {
        let i = choose|i: int|
            0 <= i < acts.len() && #[trigger] spec_starts(acts[i]) && forall|j: int|
                i < j < acts.len() ==> (#[trigger] acts[j]) is Nothing;
        assert(spec_starts(all[i]));
    }
    if spec_pending(all) {
        let i = choose|i: int|
            0 <= i < all.len() && #[trigger] spec_starts(all[i]) && forall|j: int|
                i < j < all.len() ==> (#[trigger] all[j]) is Nothing;
        if i < last {
            assert forall|j: int| i < j < acts.len() implies (#[trigger] acts[j]) is Nothing by {
                assert(all[j] is Nothing);
            }
        }
    }
}

} // verus!
