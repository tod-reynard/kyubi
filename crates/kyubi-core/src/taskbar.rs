// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What kyubi's icon in the taskbar shows, and when it flashes (D830, D831):
//! how many unread messages notify, over accounts and profiles; the badge
//! that makes of it; and the start and the end of a flash.
//!
//! Component 152 of [verification.md](../../../docs/verification.md),
//! properties TB-1 to TB-7. Whether any of it reaches the operating system
//! is [`crate::notify::delivery_of`]'s.
//!
//! - [`profile_total`]: a profile's rooms, each once;
//! - [`taskbar_total`]: the profiles together, for badge and window title;
//! - [`badge`] and [`overlay`]: what the icon shows, and the picture that
//!   Windows lays over it;
//! - [`attention_step`]: whether the icon asks for attention, step by step.
#[cfg(verus_only)]
use crate::levels::spec_notifying;
use crate::levels::Level;
#[cfg(verus_only)]
use vstd::math::{max, min};
use vstd::prelude::*;

verus! {

/// `notifications.badge`: what the icon shows of the total.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeStyle {
    /// The number.
    Number,
    /// A dot while there is anything.
    Dot,
    /// Nothing.
    Off,
}

/// `notifications.badge_profiles`: which profiles the total is over.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeProfiles {
    /// Every profile whose accounts run, shown or in the background.
    Active,
    /// Those that a window shows.
    Shown,
}

/// `notifications.flash`: how the icon asks for attention.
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
    /// The level that applies in it ([`crate::levels::room_level`]).
    pub level: Level,
    /// Its unread messages, without its threads.
    pub messages: u64,
    /// Those of them that are mentions or hold a keyword.
    pub mentions: u64,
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
        /// `notifications.flash`.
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

/// TB-1. How many of a room's unread messages count for one account: those
/// that notify at the room's level (NL-6), and none while a timed mute holds.
pub closed spec fn spec_counted(entry: RoomUnread) -> u64 {
    if entry.muted {
        0
    } else {
        spec_notifying(entry.level, entry.messages, entry.mentions)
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

/// TB-3. What the icon shows of a total.
pub closed spec fn spec_badge(style: BadgeStyle, total: u64) -> Badge {
    if total == 0 {
        Badge::Nothing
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
        // TB-1. No account's mentions are lost, and none of its messages in a
        // room at `all`.
        forall|i: int|
            0 <= i < rooms@.len() && !(#[trigger] rooms@[i]).muted && !(rooms@[i].level is Mute)
                ==> total >= rooms@[i].mentions,
        forall|i: int|
            0 <= i < rooms@.len() && !(#[trigger] rooms@[i]).muted && rooms@[i].level is All
                ==> total >= rooms@[i].messages,
        // TB-1. It is 0 exactly while nothing that notifies is unread.
        total == 0 <==> forall|i: int|
            0 <= i < rooms@.len() ==> (#[trigger] rooms@[i]).muted || rooms@[i].level is Mute || (
            rooms@[i].mentions == 0 && (rooms@[i].messages == 0 || !(rooms@[i].level is All))),
{
    let _ = rooms;
    0
}

/// Decides the total that the badge and the window's title show. `profiles`
/// has each profile whose accounts run once, with its [`profile_total`].
///
/// TB-2: the sum over all of them, or over those a window shows, held at the
/// largest a `u64` has. A room that two profiles are in counts in both. The
/// function has no precondition and never panics.
pub fn taskbar_total(profiles: &[ProfileUnread], which: BadgeProfiles) -> (total: u64)
    ensures
        total as int == min(
            spec_taskbar_total(profiles@, which, profiles@.len()),
            u64::MAX as int,
        ),
        // TB-2. No profile that counts is lost.
        forall|i: int|
            0 <= i < profiles@.len() && (which is Active || (#[trigger] profiles@[i]).shown)
                ==> total >= profiles@[i].total,
        // TB-2. It is 0 exactly while each of them has none.
        total == 0 <==> forall|i: int|
            0 <= i < profiles@.len() ==> (#[trigger] profiles@[i]).total == 0 || (which is Shown
                && !profiles@[i].shown),
{
    let _ = (profiles, which);
    0
}

/// Decides what the icon shows of the [`taskbar_total`].
///
/// TB-3: nothing at 0 or with the badge off, and else the whole number or a
/// dot. The function has no precondition and never panics.
pub fn badge(style: BadgeStyle, total: u64) -> (shown: Badge)
    ensures
        shown == spec_badge(style, total),
        shown is Nothing <==> total == 0 || style is Off,
        shown is Dot <==> total > 0 && style is Dot,
        shown is Count <==> total > 0 && style is Number,
        shown is Count ==> shown->Count_0 == total,
{
    let _ = (style, total);
    Badge::Nothing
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
    let _ = badge;
    Overlay::Nothing
}

/// Decides what the icon does when something happened, and what to remember
/// of it. There is one state for all of kyubi's windows and profiles.
///
/// TB-5: a flash starts exactly for a new notification while no window of
/// kyubi is the active one and `notifications.flash` is not off, also where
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
    let _ = event;
    (state, FlashAct::Nothing)
}

/// TB-1 in values. A direct message at `all` with three unread messages, a
/// room at `mentions` with forty of which two mention the user, one at `quiet`
/// with nine of which one does, one at `mute` and one under a timed mute, both
/// full of mentions: six.
pub proof fn lemma_tb1_a_profile_in_values()
    ensures
        ({
            let entry = |room: u64, level: Level, messages: u64, mentions: u64, muted: bool|
                RoomUnread { room, level, messages, mentions, muted };
            &&& spec_profile_total(
                seq![
                    entry(1, Level::All, 3, 0, false),
                    entry(2, Level::Mentions, 40, 2, false),
                    entry(3, Level::Quiet, 9, 1, false),
                    entry(4, Level::Mute, 8, 8, false),
                    entry(5, Level::All, 7, 7, true),
                ],
            ) == 6
            // Two accounts in one room at `all`, both with its three messages.
            &&& spec_profile_total(
                seq![entry(1, Level::All, 3, 0, false), entry(1, Level::All, 3, 1, false)],
            ) == 3
            // An account that muted the room does not silence the other.
            &&& spec_profile_total(
                seq![entry(1, Level::All, 5, 5, true), entry(1, Level::Mentions, 5, 1, false)],
            ) == 1
            &&& spec_profile_total(seq![]) == 0
        }),
{
}

/// TB-1. Two entries, whatever they are: the larger where they are of one
/// room, and else both, in either order.
pub proof fn lemma_tb1_two_entries(a: RoomUnread, b: RoomUnread)
    ensures
        a.room == b.room && spec_counted(a) >= spec_counted(b) ==> spec_profile_total(seq![a, b])
            == spec_counted(a) && spec_profile_total(seq![b, a]) == spec_counted(a),
        a.room != b.room ==> spec_profile_total(seq![a, b]) == spec_counted(a) + spec_counted(b),
{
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
}

/// TB-1. An entry of a room with nothing unread, or that is muted, may stand
/// anywhere or be left out.
pub proof fn lemma_tb1_what_counts_nothing_adds_nothing(
    before: Seq<RoomUnread>,
    entry: RoomUnread,
    after: Seq<RoomUnread>,
)
    requires
        entry.muted || (entry.messages == 0 && entry.mentions == 0),
    ensures
        spec_profile_total(before.push(entry) + after) == spec_profile_total(before + after),
{
}

/// TB-2 in values. The shown profile has two and one in the background three:
/// five over the active ones, two over the shown.
pub proof fn lemma_tb2_two_profiles_in_values()
    ensures
        ({
            let shown = ProfileUnread { shown: true, total: 2 };
            let behind = ProfileUnread { shown: false, total: 3 };
            &&& spec_taskbar_total(seq![shown, behind], BadgeProfiles::Active, 2) == 5
            &&& spec_taskbar_total(seq![shown, behind], BadgeProfiles::Shown, 2) == 2
            &&& spec_taskbar_total(seq![behind, shown], BadgeProfiles::Shown, 2) == 2
            &&& spec_taskbar_total(seq![shown, shown], BadgeProfiles::Shown, 2) == 4
            &&& spec_taskbar_total(seq![behind], BadgeProfiles::Shown, 1) == 0
        }),
{
}

/// TB-3 and TB-4 in values.
pub proof fn lemma_tb4_the_badge_in_values()
    ensures
        spec_overlay(spec_badge(BadgeStyle::Number, 0)) is Nothing,
        spec_overlay(spec_badge(BadgeStyle::Number, 1)) == Overlay::Digit(1),
        spec_overlay(spec_badge(BadgeStyle::Number, 9)) == Overlay::Digit(9),
        spec_overlay(spec_badge(BadgeStyle::Number, 10)) is OverNine,
        spec_overlay(spec_badge(BadgeStyle::Number, 257)) is OverNine,
        spec_overlay(spec_badge(BadgeStyle::Dot, 0)) is Nothing,
        spec_overlay(spec_badge(BadgeStyle::Dot, 257)) is Dot,
        spec_overlay(spec_badge(BadgeStyle::Off, 257)) is Nothing,
        spec_badge(BadgeStyle::Number, 257) == Badge::Count(257),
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
            ).1 =~= seq![start, none, none, stop]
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
            ).1 =~= seq![none, start, none, none, stop, none]
            // Another account joins the notification, and a second message
            // comes.
            &&& spec_run(seq![new, notified(false, false), new]).1 =~= seq![start, none, start]
            // The user is there; and then turns away.
            &&& spec_run(
                seq![FlashEvent::Activated, notified(true, true), new, FlashEvent::Activated],
            ).1 =~= seq![none, none, start, stop]
        }),
{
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
}

} // verus!
