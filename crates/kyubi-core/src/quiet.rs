// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Quiet and its reasons: whether a timed mute or quiet hours silence what
//! the notification decision would show, which highlights a mute leaves out
//! of the total, and why a message or a room does or does not notify.
//!
//! Component 101 of [verification.md](../../../docs/verification.md),
//! properties QT-1 to QT-10 (D340 to D342). It wraps component 10
//! ([`crate::notify`]) and changes nothing of it:
//!
//! - [`decide_with_quiet`] asks [`decide_notification`] first, and turns what
//!   that would show into silence while the account's timed mute, the room's or
//!   quiet hours hold ([`quiet_reason`]);
//! - [`mute_for`] starts a mute, [`mute_holds`] says whether one still holds,
//!   and [`next_end`] when the window has to look again;
//! - [`quiet_hours_hold`] reads the quiet hours of an (account, room) at a
//!   local day and minute;
//! - [`counted_highlights`] and [`account_is_muted`] are what a mute does to
//!   the total: they go into [`account_counts`];
//! - [`why_message`] and [`room_outlook`] answer "Does this notify?".
//!
//! Times are milliseconds since the Unix epoch by this machine's wall clock,
//! which the user or the system can set back; every answer is about the time
//! it is given. The local day and minute are the shell's, from the same clock.
//!
//! [`decide_notification`]: crate::notify::decide_notification
//! [`account_counts`]: crate::notify::account_counts
#[cfg(verus_only)]
use crate::notify::{AnswerModel, EventModel, spec_notify};
use crate::notify::{EventFacts, Notification, NotificationModel, NotifySettings, Shown, Silence};
use vstd::prelude::*;

verus! {

/// QT-1. Whether a mute holds at `now`: one without an end always, and one
/// with an end strictly before it.
pub closed spec fn spec_mute_holds(mute: Option<Mute>, now: u64) -> bool {
    match mute {
        None => false,
        Some(Mute::Always) => true,
        Some(Mute::Until(end)) => now < end,
    }
}

/// QT-2. When a mute of `minutes` from `now` ends, held at the latest time
/// there is.
pub closed spec fn spec_end_after(minutes: u64, now: u64) -> u64 {
    let end = now as int + minutes as int * 60_000;
    if end > u64::MAX {
        u64::MAX
    } else {
        end as u64
    }
}

/// QT-2. The mute of a length, or none for one that would not hold even now.
pub closed spec fn spec_mute_for(length: Length, now: u64) -> Option<Mute> {
    let mute = match length {
        Length::Always => Mute::Always,
        Length::At(end) => Mute::Until(end),
        Length::Minutes(minutes) => Mute::Until(spec_end_after(minutes, now)),
    };
    if spec_mute_holds(Some(mute), now) {
        Some(mute)
    } else {
        None
    }
}

/// QT-3. Whether a mute holds at `now` and ends at `end`.
pub closed spec fn spec_ends_at(mute: Mute, now: u64, end: u64) -> bool {
    mute == Mute::Until(end) && now < end
}

/// QT-3. Whether `next` is the earliest end of the mutes that hold at `now`
/// and have one, or `None` where none has.
pub closed spec fn spec_is_next_end(mutes: Seq<Mute>, now: u64, next: Option<u64>) -> bool {
    match next {
        Some(end) => {
            &&& exists|i: int| 0 <= i < mutes.len() && spec_ends_at(#[trigger] mutes[i], now, end)
            &&& forall|i: int, other: u64|
                0 <= i < mutes.len() && #[trigger] spec_ends_at(mutes[i], now, other) ==> end
                    <= other
        },
        None => forall|i: int, other: u64|
            0 <= i < mutes.len() ==> !(#[trigger] spec_ends_at(mutes[i], now, other)),
    }
}

/// QT-4. A weekday's place in the lists of days: Monday is 0.
pub closed spec fn spec_place(day: Weekday) -> int {
    match day {
        Weekday::Monday => 0,
        Weekday::Tuesday => 1,
        Weekday::Wednesday => 2,
        Weekday::Thursday => 3,
        Weekday::Friday => 4,
        Weekday::Saturday => 5,
        Weekday::Sunday => 6,
    }
}

/// QT-4. The place of the day before: Sunday's for Monday.
pub closed spec fn spec_place_before(day: Weekday) -> int {
    if day is Monday {
        6
    } else {
        spec_place(day) - 1
    }
}

/// QT-4. Whether a span that begins today holds: from its start on, until its
/// end where that is later the same day.
pub closed spec fn spec_todays_span(hours: QuietHours, at: LocalTime) -> bool {
    &&& hours.days@[spec_place(at.day)]
    &&& hours.from <= at.minute
    &&& hours.from < hours.to ==> at.minute < hours.to
    &&& hours.from != hours.to
}

/// QT-4. Whether the span that began yesterday still holds: it runs over
/// midnight, and its end is not reached.
pub closed spec fn spec_yesterdays_span(hours: QuietHours, at: LocalTime) -> bool {
    hours.days@[spec_place_before(at.day)] && hours.to < hours.from && at.minute < hours.to
}

/// QT-4. Whether quiet hours hold: they are on, and the day is quiet as a
/// whole or a span that begins today or began yesterday holds.
pub closed spec fn spec_quiet_hours_hold(hours: QuietHours, at: LocalTime) -> bool {
    hours.on && (hours.whole_days@[spec_place(at.day)] || spec_todays_span(hours, at)
        || spec_yesterdays_span(hours, at))
}

/// QT-4. The other form of a span, for the lemmas: whether the span that
/// begins on the day at place `begins` holds, by the minutes that passed since
/// its start in a week of 10,080 minutes that goes round.
pub closed spec fn spec_span_of_the_week(hours: QuietHours, begins: int, at: LocalTime) -> bool {
    let length = if hours.to == hours.from {
        0int
    } else if hours.to > hours.from {
        hours.to - hours.from
    } else {
        hours.to + 1440 - hours.from
    };
    let passed = (spec_place(at.day) * 1440 + at.minute) - (begins * 1440 + hours.from);
    hours.days@[begins] && passed % 10080 < length
}

/// QT-5. What silences the (account, room) now, if anything: the account's
/// timed mute, then the room's, then quiet hours.
pub closed spec fn spec_quiet_reason(facts: QuietFacts) -> Option<Quiet> {
    if spec_mute_holds(facts.account, facts.now) {
        Some(Quiet::AccountMuted(facts.account->0))
    } else if spec_mute_holds(facts.room, facts.now) {
        Some(Quiet::RoomMuted(facts.room->0))
    } else if spec_quiet_hours_hold(facts.hours, facts.at) {
        Some(Quiet::QuietHours)
    } else {
        None
    }
}

/// QT-6. The notification decision with quiet: what the decision silences
/// keeps its reason, and what it would show is silent while something is
/// quiet.
pub closed spec fn spec_decide_with_quiet(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
    quiet: QuietFacts,
) -> QuietAnswerModel {
    match spec_notify(ev, s, own, already) {
        AnswerModel::Silent(reason) => QuietAnswerModel::Silent(Reason::Rule(reason)),
        AnswerModel::Show(notification) => match spec_quiet_reason(quiet) {
            Some(reason) => QuietAnswerModel::Silent(Reason::Quiet(reason)),
            None => QuietAnswerModel::Show(notification),
        },
        AnswerModel::Merge(notification) => match spec_quiet_reason(quiet) {
            Some(reason) => QuietAnswerModel::Silent(Reason::Quiet(reason)),
            None => QuietAnswerModel::Merge(notification),
        },
    }
}

/// QT-7. What one room adds to its account's highlights: nothing while its
/// mute holds.
pub closed spec fn spec_counted(room: RoomCount, now: u64) -> u64 {
    if spec_mute_holds(room.mute, now) {
        0
    } else {
        room.highlights
    }
}

/// QT-7. Whether an account is muted: by its setting or by its timed mute.
pub closed spec fn spec_account_is_muted(setting: bool, mute: Option<Mute>, now: u64) -> bool {
    setting || spec_mute_holds(mute, now)
}

/// QT-8. Why a message did or did not notify: what was decided, then that the
/// account sent it, then the push rule that matches it now.
pub closed spec fn spec_why_message(facts: MessageFacts) -> Why {
    match facts.decided {
        Some(Outcome::Shown) => Why::Notified,
        Some(Outcome::Silent(reason)) => Why::Silent(reason),
        None => if facts.own {
            Why::Own
        } else {
            match facts.rule {
                PushRule::Unknown => Why::Unknown,
                PushRule::Notifies => Why::NotNew,
                rule => Why::Rule(rule),
            }
        },
    }
}

/// QT-9. What of the settings and of quiet silences every event of a room
/// that is no exception to them: the settings in the notification decision's
/// order, then quiet.
pub closed spec fn spec_silences_all(s: NotifySettings, quiet: QuietFacts) -> Option<Reason> {
    if !s.enabled {
        Some(Reason::Rule(Silence::Disabled))
    } else if s.muted {
        Some(Reason::Rule(Silence::Muted))
    } else if s.do_not_disturb {
        Some(Reason::Rule(Silence::DoNotDisturb))
    } else {
        match spec_quiet_reason(quiet) {
            Some(reason) => Some(Reason::Quiet(reason)),
            None => None,
        }
    }
}

/// QT-9. What a new message in a room would do now: push rules that let
/// nothing through come first, then what silences everything, then what the
/// push rules let through.
pub closed spec fn spec_room_outlook(
    push: RoomPush,
    s: NotifySettings,
    quiet: QuietFacts,
) -> Outlook {
    if push is Nothing || push is AllOff {
        Outlook::Off(push)
    } else {
        match spec_silences_all(s, quiet) {
            Some(reason) => Outlook::Silent(reason),
            None => match push {
                RoomPush::Every => Outlook::Every,
                RoomPush::Mentions => Outlook::Mentions,
                _ => Outlook::Unknown,
            },
        }
    }
}

/// A timed mute of a room or an account, as the account's store keeps it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mute {
    /// It ends at this time, in milliseconds since the Unix epoch.
    Until(u64),
    /// It has no end: it holds until it is taken off.
    Always,
}

/// How long a mute is to last.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Length {
    /// This many minutes from now.
    Minutes(u64),
    /// Until this time, in milliseconds since the Unix epoch.
    At(u64),
    /// Until it is taken off.
    Always,
}

/// A day of the week.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weekday {
    /// Monday, at place 0 of the lists of days.
    Monday,
    /// Tuesday, at place 1.
    Tuesday,
    /// Wednesday, at place 2.
    Wednesday,
    /// Thursday, at place 3.
    Thursday,
    /// Friday, at place 4.
    Friday,
    /// Saturday, at place 5.
    Saturday,
    /// Sunday, at place 6.
    Sunday,
}

/// The quiet hours resolved for an (account, room). The lists of days start
/// with Monday.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct QuietHours {
    /// `notifications.quiet_hours`.
    pub on: bool,
    /// `notifications.quiet_from`, in minutes of the day.
    pub from: u16,
    /// `notifications.quiet_to`, in minutes of the day.
    pub to: u16,
    /// `notifications.quiet_days`: the days a span begins on.
    pub days: [bool; 7],
    /// `notifications.quiet_whole_days`: the days quiet from midnight to
    /// midnight.
    pub whole_days: [bool; 7],
}

/// A day and a minute of it by this machine's local time.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    /// The day of the week.
    pub day: Weekday,
    /// The minute of the day, from 0 to 1,439.
    pub minute: u16,
}

/// What can make an (account, room) quiet, beside the settings of the
/// notification decision.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct QuietFacts {
    /// The room's timed mute, set through this account.
    pub room: Option<Mute>,
    /// The account's timed mute.
    pub account: Option<Mute>,
    /// The quiet hours resolved for the (account, room).
    pub hours: QuietHours,
    /// Now, in milliseconds since the Unix epoch.
    pub now: u64,
    /// Now, by local time.
    pub at: LocalTime,
}

/// What makes an (account, room) quiet.
#[expect(
    clippy::enum_variant_names,
    reason = "quiet hours is the design's name for one of them"
)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quiet {
    /// The room's timed mute.
    RoomMuted(Mute),
    /// The account's timed mute.
    AccountMuted(Mute),
    /// Quiet hours.
    QuietHours,
}

/// Why nothing is shown for an event.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The notification decision shows nothing for it, for this reason.
    Rule(Silence),
    /// It would show something, and this is quiet.
    Quiet(Quiet),
}

/// The answer of [`decide_with_quiet`], as the specification reads it.
pub ghost enum QuietAnswerModel {
    /// Nothing is shown.
    Silent(Reason),
    /// A new notification is shown.
    Show(NotificationModel),
    /// The notification already shown for the event is replaced.
    Merge(NotificationModel),
}

/// The answer of [`decide_with_quiet`].
pub enum QuietAnswer<'a> {
    /// Nothing is shown, and why.
    Silent(Reason),
    /// Show this notification: none is shown for the event yet.
    Show(Notification<'a>),
    /// Replace the notification already shown for the event with this one.
    Merge(Notification<'a>),
}

impl View for QuietAnswer<'_> {
    type V = QuietAnswerModel;

    open spec fn view(&self) -> QuietAnswerModel {
        match self {
            QuietAnswer::Silent(reason) => QuietAnswerModel::Silent(*reason),
            QuietAnswer::Show(notification) => QuietAnswerModel::Show(notification@),
            QuietAnswer::Merge(notification) => QuietAnswerModel::Merge(notification@),
        }
    }
}

/// A room's highlights, and its timed mute.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomCount {
    /// The room's highlight count.
    pub highlights: u64,
    /// The room's timed mute, set through the counted account.
    pub mute: Option<Mute>,
}

/// What the window recorded when an event was decided for an account.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// A notification was shown, or one already shown was replaced.
    Shown,
    /// Nothing was shown, and why.
    Silent(Reason),
}

/// The push rule that matches a message now, as the account's actor names it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PushRule {
    /// The push rules, or the message, could not be read.
    Unknown,
    /// A rule that notifies.
    Notifies,
    /// No rule matches.
    NoRule,
    /// The rule that turns every notification of the account off.
    AllOff,
    /// A rule that silences the room.
    RoomMuted,
    /// The room lets only mentions through, and this is none.
    RoomMentionsOnly,
    /// A rule that silences the sender.
    SenderMuted,
    /// The rule for notices, which bots send.
    Notice,
    /// The rule for edits.
    Edit,
    /// The rule for reactions.
    Reaction,
    /// The rule for changes of membership.
    Membership,
    /// Another rule that says nothing.
    Other,
}

/// What is known of a message whose notification is asked about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MessageFacts {
    /// Whether the asked account sent it.
    pub own: bool,
    /// What was decided for the account when it came, if anything was.
    pub decided: Option<Outcome>,
    /// The push rule that matches it now.
    pub rule: PushRule,
}

/// Why a message did or did not notify.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It notified.
    Notified,
    /// It was decided, and nothing was shown for this reason.
    Silent(Reason),
    /// The account sent it itself.
    Own,
    /// This push rule matches it and says nothing. Never `Unknown` or
    /// `Notifies`.
    Rule(PushRule),
    /// A push rule would notify, and nothing was decided: it did not come as
    /// a new message.
    NotNew,
    /// It is not known.
    Unknown,
}

/// What an account's push rules let through of a room's ordinary messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomPush {
    /// The push rules could not be read.
    Unknown,
    /// Every message.
    Every,
    /// Mentions alone.
    Mentions,
    /// Nothing of the room.
    Nothing,
    /// Nothing of any room.
    AllOff,
}

/// Whether a new message in a room would notify now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outlook {
    /// Every one would.
    Every,
    /// A mention would.
    Mentions,
    /// None would, for this reason.
    Silent(Reason),
    /// None would, by the push rules. Only ever `Nothing` or `AllOff`.
    Off(RoomPush),
    /// Nothing here silences the room, and its push rules are not known.
    Unknown,
}

/// Starts a mute of a length at `now`, in milliseconds since the Unix epoch.
///
/// QT-2: the mute ends the given minutes after `now`, at the given time, or
/// not at all. An end past the largest time is held there, never wrapped. A
/// length that would not hold even now (0 minutes, a time that is not after
/// `now`) gives `None`. The function has no precondition and never panics.
pub fn mute_for(length: Length, now: u64) -> (mute: Option<Mute>)
    ensures
        mute == spec_mute_for(length, now),
        // Without an end.
        length is Always ==> mute == Some(Mute::Always),
        // Until a time: that time, exactly when it is still to come.
        length matches Length::At(end) ==> mute == if end > now {
            Some(Mute::Until(end))
        } else {
            None
        },
        // For minutes: 60,000 milliseconds each, none for none of them, and
        // the largest time in place of a later one.
        length == Length::Minutes(0) ==> mute is None,
        length matches Length::Minutes(minutes) ==> (minutes > 0 && now + minutes * 60_000
            <= u64::MAX ==> mute == Some(Mute::Until((now + minutes * 60_000) as u64))),
        length matches Length::Minutes(minutes) ==> (now < u64::MAX && now + minutes * 60_000
            > u64::MAX ==> mute == Some(Mute::Until(u64::MAX))),
        now == u64::MAX && !(length is Always) ==> mute is None,
{
    // A stub (D71): the verus-prover writes the body. It never mutes, which
    // QT-2 refuses for a length without an end.
    let _ = (length, now);
    None
}

/// Whether a mute holds at `now`, in milliseconds since the Unix epoch.
///
/// QT-1: one without an end holds, and one with an end holds at every time
/// before it, and neither at it nor after it. None does not hold. The function
/// has no precondition and never panics.
pub fn mute_holds(mute: Option<Mute>, now: u64) -> (holds: bool)
    ensures
        holds == spec_mute_holds(mute, now),
        mute is None ==> !holds,
        mute == Some(Mute::Always) ==> holds,
        mute matches Some(Mute::Until(end)) ==> (now >= end ==> !holds),
        mute matches Some(Mute::Until(end)) ==> (now < end ==> holds),
{
    // A stub (D71): the verus-prover writes the body. Nothing holds, which
    // QT-1 refuses for a mute without an end.
    let _ = (mute, now);
    false
}

/// The earliest end of the mutes that hold at `now` and have one: when the
/// window has to look again.
///
/// QT-3: until that time no given mute starts or stops holding, and at it one
/// stops. `None` says that none ever will. The function has no precondition
/// and never panics.
pub fn next_end(mutes: &[Mute], now: u64) -> (next: Option<u64>)
    ensures
        spec_is_next_end(mutes@, now, next),
        // It is to come, and some mute ends at it.
        next matches Some(end) ==> now < end && mutes@.contains(Mute::Until(end)),
        // No mute has an end between now and it.
        next matches Some(end) ==> forall|i: int|
            0 <= i < mutes@.len() ==> !((#[trigger] mutes@[i]) matches Mute::Until(other) && now
                < other < end),
        // Where there is none, every mute has ended or has no end.
        next is None <==> forall|i: int|
            0 <= i < mutes@.len() ==> !((#[trigger] mutes@[i]) matches Mute::Until(other) && now
                < other),
{
    // A stub (D71): the verus-prover writes the body. It never looks again,
    // which QT-3 refuses where a mute has an end to come.
    let _ = (mutes, now);
    None
}

/// Whether quiet hours hold at a local time.
///
/// QT-4: they hold only while they are on. They hold all of a whole day. A
/// span of a day whose end is after its start holds from its start until
/// before its end; one whose end is before its start holds from its start to
/// midnight, and the next day until before its end, whatever that day's own
/// entry says; equal times give no span. The function has no precondition and
/// never panics.
pub fn quiet_hours_hold(hours: &QuietHours, at: LocalTime) -> (holds: bool)
    ensures
        holds == spec_quiet_hours_hold(*hours, at),
        !hours.on ==> !holds,
        // A whole day, at every minute of it. Monday's entry is the first and
        // Sunday's the last.
        hours.on && hours.whole_days@[0] && at.day is Monday ==> holds,
        hours.on && hours.whole_days@[5] && at.day is Saturday ==> holds,
        hours.on && hours.whole_days@[6] && at.day is Sunday ==> holds,
        // A span that begins on Monday, on that day, and past midnight when it
        // runs over it; and Monday morning, which is Sunday's span.
        hours.on && hours.days@[0] && at.day is Monday && hours.from <= at.minute && (at.minute
            < hours.to || hours.to < hours.from) ==> holds,
        hours.on && hours.days@[0] && at.day is Tuesday && at.minute < hours.to && hours.to
            < hours.from ==> holds,
        hours.on && hours.days@[6] && at.day is Monday && at.minute < hours.to && hours.to
            < hours.from ==> holds,
        // Equal times: the whole days alone.
        hours.from == hours.to && (forall|i: int| 0 <= i < 7 ==> !(#[trigger] hours.whole_days@[i]))
            ==> !holds,
        // At the end of a span, and on until one starts, nothing holds.
        hours.to <= at.minute < hours.from && (forall|i: int|
            0 <= i < 7 ==> !(#[trigger] hours.whole_days@[i])) ==> !holds,
        // Without a day there is no span.
        (forall|i: int| 0 <= i < 7 ==> !(#[trigger] hours.whole_days@[i])) && (forall|i: int|
            0 <= i < 7 ==> !(#[trigger] hours.days@[i])) ==> !holds,
{
    // A stub (D71): the verus-prover writes the body. It is never quiet,
    // which QT-4 refuses on a whole day.
    let _ = (hours, at);
    false
}

/// What makes an (account, room) quiet now, or `None` where nothing does.
///
/// QT-5: the first that holds of the account's timed mute, the room's and
/// quiet hours. A mute is named with its end as it was given. The function has
/// no precondition and never panics.
pub fn quiet_reason(facts: &QuietFacts) -> (reason: Option<Quiet>)
    ensures
        reason == spec_quiet_reason(*facts),
        // Nothing is named that does not hold.
        reason matches Some(Quiet::AccountMuted(mute)) ==> facts.account == Some(mute) && (
        mute matches Mute::Until(end) ==> facts.now < end),
        reason matches Some(Quiet::RoomMuted(mute)) ==> facts.room == Some(mute) && (
        mute matches Mute::Until(end) ==> facts.now < end),
        reason == Some(Quiet::QuietHours) ==> facts.hours.on,
        // What holds is named, the account's mute before the room's.
        facts.account == Some(Mute::Always) ==> reason == Some(Quiet::AccountMuted(Mute::Always)),
        facts.account matches Some(Mute::Until(end)) ==> (facts.now < end ==> reason == Some(
            Quiet::AccountMuted(Mute::Until(end)),
        )),
        facts.account is None && facts.room == Some(Mute::Always) ==> reason == Some(
            Quiet::RoomMuted(Mute::Always),
        ),
        facts.room matches Some(Mute::Until(end)) ==> (facts.account is None && facts.now < end
            ==> reason == Some(Quiet::RoomMuted(Mute::Until(end)))),
        // Without a mute, quiet hours alone decide.
        facts.account is None && facts.room is None ==> reason == if spec_quiet_hours_hold(
            facts.hours,
            facts.at,
        ) {
            Some(Quiet::QuietHours)
        } else {
            None
        },
{
    // A stub (D71): the verus-prover writes the body. Nothing is quiet, which
    // QT-5 refuses for an account muted without an end.
    let _ = facts;
    None
}

/// Decides whether an event one account received produces a notification, and
/// which, with quiet. The first four arguments are
/// [`decide_notification`](crate::notify::decide_notification)'s, and `quiet`
/// holds the mutes and quiet hours of the event's (account, room) and the time
/// now.
///
/// - QT-6: what the notification decision silences stays silent for its
///   reason. What it would show, new or merged, is shown exactly as it says
///   when nothing is quiet ([`quiet_reason`]), and is silent for the quiet
///   that holds otherwise.
/// - QT-10: the function has no precondition and never panics.
pub fn decide_with_quiet<'a>(
    ev: &EventFacts<'a>,
    s: NotifySettings,
    own: &[u64],
    already: &[Shown],
    quiet: &QuietFacts,
) -> (answer: QuietAnswer<'a>)
    ensures
        answer@ == spec_decide_with_quiet(ev@, s, own@, already@, *quiet),
        // Quiet shows nothing the notification decision would not, and
        // changes nothing of what is shown.
        answer@ matches QuietAnswerModel::Show(shown) ==> spec_notify(ev@, s, own@, already@)
            == AnswerModel::Show(shown),
        answer@ matches QuietAnswerModel::Merge(merged) ==> spec_notify(ev@, s, own@, already@)
            == AnswerModel::Merge(merged),
        // A reason of the decision is the decision's, and it is kept.
        spec_notify(ev@, s, own@, already@) matches AnswerModel::Silent(reason) ==> answer@
            == QuietAnswerModel::Silent(Reason::Rule(reason)),
        answer@ matches QuietAnswerModel::Silent(Reason::Rule(reason)) ==> spec_notify(
            ev@,
            s,
            own@,
            already@,
        ) == AnswerModel::Silent(reason),
        // Nothing is shown while a mute holds.
        quiet.account == Some(Mute::Always) || quiet.room == Some(Mute::Always)
            ==> answer is Silent,
        quiet.account matches Some(Mute::Until(end)) ==> (quiet.now < end ==> answer is Silent),
        quiet.room matches Some(Mute::Until(end)) ==> (quiet.now < end ==> answer is Silent),
        // Without mutes and with quiet hours off, only the decision silences.
        quiet.account is None && quiet.room is None && !quiet.hours.on ==> !(
        answer@ matches QuietAnswerModel::Silent(Reason::Quiet(_))),
{
    // A stub (D71): the verus-prover writes the body. It shows nothing, which
    // QT-6 refuses where the notification decision shows something.
    let _ = (ev, s, own, already, quiet);
    QuietAnswer::Silent(Reason::Rule(Silence::Disabled))
}

/// What each of an account's rooms adds to the account's highlights, in the
/// rooms' order, for
/// [`account_counts`](crate::notify::account_counts).
///
/// QT-7: a room whose timed mute holds at `now` adds nothing, and every other
/// its own count. The function has no precondition and never panics.
pub fn counted_highlights(rooms: &[RoomCount], now: u64) -> (counted: Vec<u64>)
    ensures
        counted@.len() == rooms@.len(),
        forall|i: int|
            0 <= i < rooms@.len() ==> #[trigger] counted@[i] == spec_counted(rooms@[i], now),
        // A room without a mute, one muted without an end, and one muted
        // until a time.
        forall|i: int|
            0 <= i < rooms@.len() && rooms@[i].mute is None ==> #[trigger] counted@[i]
                == rooms@[i].highlights,
        forall|i: int|
            0 <= i < rooms@.len() && rooms@[i].mute == Some(Mute::Always) ==> #[trigger] counted@[i]
                == 0,
        forall|i: int|
            0 <= i < rooms@.len() ==> (rooms@[i].mute matches Some(Mute::Until(end))
                ==> #[trigger] counted@[i] == if end > now {
                0
            } else {
                rooms@[i].highlights
            }),
{
    // A stub (D71): the verus-prover writes the body. It counts no room,
    // which QT-7 refuses where there is one.
    let _ = (rooms, now);
    Vec::new()
}

/// Whether an account counts as muted for the total: `setting` is
/// `notifications.muted`, and `mute` its timed mute.
///
/// QT-7: it is while either holds. The function has no precondition and never
/// panics.
pub fn account_is_muted(setting: bool, mute: Option<Mute>, now: u64) -> (muted: bool)
    ensures
        muted == spec_account_is_muted(setting, mute, now),
        setting ==> muted,
        mute is None ==> muted == setting,
        mute == Some(Mute::Always) ==> muted,
        mute matches Some(Mute::Until(end)) ==> (now < end ==> muted),
        mute matches Some(Mute::Until(end)) ==> (now >= end ==> muted == setting),
{
    // A stub (D71): the verus-prover writes the body. No account is muted,
    // which QT-7 refuses for one whose setting is on.
    let _ = (setting, mute, now);
    false
}

/// Says why a message did or did not notify the account it is asked for.
///
/// QT-8: what was decided when it came is the answer, whatever else is true.
/// Where nothing was, a message the account sent itself is its own, and for
/// any other the push rule that matches it now is the answer: one that says
/// nothing is the reason, one that would notify means the message did not come
/// as a new one, and where the rule is not known neither is the reason. The
/// function has no precondition and never panics.
pub fn why_message(facts: &MessageFacts) -> (why: Why)
    ensures
        why == spec_why_message(*facts),
        // What was decided.
        why == Why::Notified <==> facts.decided == Some(Outcome::Shown),
        facts.decided matches Some(Outcome::Silent(reason)) ==> why == Why::Silent(reason),
        why matches Why::Silent(reason) ==> facts.decided == Some(Outcome::Silent(reason)),
        // Where nothing was: its own message, whatever the rule.
        why == Why::Own <==> facts.decided is None && facts.own,
        // Then the rule, each named as it is.
        why == Why::Unknown <==> facts.decided is None && !facts.own && facts.rule is Unknown,
        why == Why::NotNew <==> facts.decided is None && !facts.own && facts.rule is Notifies,
        why matches Why::Rule(rule) ==> rule == facts.rule && !(rule is Unknown) && !(
        rule is Notifies),
{
    // A stub (D71): the verus-prover writes the body. It never knows, which
    // QT-8 refuses for a message something was decided for.
    let _ = facts;
    Why::Unknown
}

/// Says whether a new message in a room would notify now. `push` is what the
/// account's push rules let through of the room, `s` the settings resolved for
/// the (account, room) and `quiet` its mutes and quiet hours.
///
/// QT-9: push rules that let nothing through come first. Then the first of the
/// settings and of quiet that silences everything there, whatever the push
/// rules are, also where they are not known. Where nothing does, the answer is
/// what the push rules let through. So it agrees with
/// [`decide_with_quiet`]: an event the push rules let through, which is no
/// thread reply, not from an own account and not named already, is shown
/// exactly where the answer is not `Silent`, and is silent for the same reason
/// where it is. The function has no precondition and never panics.
pub fn room_outlook(push: RoomPush, s: NotifySettings, quiet: &QuietFacts) -> (outlook: Outlook)
    ensures
        outlook == spec_room_outlook(push, s, *quiet),
        // The push rules first.
        push is Nothing ==> outlook == Outlook::Off(RoomPush::Nothing),
        push is AllOff ==> outlook == Outlook::Off(RoomPush::AllOff),
        outlook is Off ==> push is Nothing || push is AllOff,
        // Then the settings, in the decision's order.
        !(outlook is Off) && !s.enabled ==> outlook == Outlook::Silent(
            Reason::Rule(Silence::Disabled),
        ),
        !(outlook is Off) && s.enabled && s.muted ==> outlook == Outlook::Silent(
            Reason::Rule(Silence::Muted),
        ),
        !(outlook is Off) && s.enabled && !s.muted && s.do_not_disturb ==> outlook
            == Outlook::Silent(Reason::Rule(Silence::DoNotDisturb)),
        // Then quiet, for its own reason.
        !(outlook is Off) && s.enabled && !s.muted && !s.do_not_disturb ==> match spec_quiet_reason(
            *quiet,
        ) {
            Some(reason) => outlook == Outlook::Silent(Reason::Quiet(reason)),
            None => !(outlook is Silent),
        },
        // Then what the push rules let through, as it was given.
        outlook is Every ==> push is Every,
        outlook is Mentions ==> push is Mentions,
        outlook is Unknown ==> push is Unknown,
{
    // A stub (D71): the verus-prover writes the body. It never knows, which
    // QT-9 refuses for push rules that let nothing through.
    let _ = (push, s, quiet);
    Outlook::Unknown
}

/// QT-1, QT-2. A mute as it is started holds from now until its end and not at
/// it nor later; one started without an end holds at every time. Every mute
/// that holds at a time holds at every earlier one.
pub proof fn lemma_qt2_a_mute_holds_from_now_to_its_end(length: Length, now: u64, t: u64)
    ensures
        spec_mute_for(length, now) matches Some(mute) ==> spec_mute_holds(Some(mute), now),
        spec_mute_for(length, now) matches Some(Mute::Until(end)) ==> (spec_mute_holds(
            Some(Mute::Until(end)),
            t,
        ) <==> t < end),
        spec_mute_for(length, now) == Some(Mute::Always) <==> length is Always,
        forall|mute: Option<Mute>, earlier: u64|
            earlier <= t && #[trigger] spec_mute_holds(mute, t) ==> #[trigger] spec_mute_holds(
                mute,
                earlier,
            ),
{
}

/// QT-2, in values. Eight hours from one second after the epoch end at
/// 28,801,000. One minute is 60,000 milliseconds. None is no mute. A time that
/// is now is none, and one a millisecond later is one. More minutes than the
/// clock can count hold until the largest time, and at that time nothing with
/// an end can be started.
pub proof fn lemma_qt2_lengths_in_values()
    ensures
        spec_mute_for(Length::Minutes(480), 1_000) == Some(Mute::Until(28_801_000)),
        spec_mute_for(Length::Minutes(1), 0) == Some(Mute::Until(60_000)),
        spec_mute_for(Length::Minutes(0), 1_000) is None,
        spec_mute_for(Length::At(5_000), 5_000) is None,
        spec_mute_for(Length::At(4_999), 5_000) is None,
        spec_mute_for(Length::At(5_001), 5_000) == Some(Mute::Until(5_001)),
        spec_mute_for(Length::Minutes(u64::MAX), 1_000) == Some(Mute::Until(u64::MAX)),
        spec_mute_for(Length::Minutes(5), u64::MAX) is None,
        spec_mute_for(Length::Always, u64::MAX) == Some(Mute::Always),
{
}

/// QT-3. What the window relies on: from now until before the next end every
/// mute holds exactly if it holds now, and at that end one that held does not.
/// Without a next end, every mute holds for ever exactly if it holds now.
pub proof fn lemma_qt3_nothing_changes_before_the_next_end(
    mutes: Seq<Mute>,
    now: u64,
    next: Option<u64>,
    t: u64,
)
    requires
        spec_is_next_end(mutes, now, next),
        now <= t,
        next matches Some(end) ==> t < end,
    ensures
        forall|i: int|
            0 <= i < mutes.len() ==> (spec_mute_holds(Some(#[trigger] mutes[i]), t)
                <==> spec_mute_holds(Some(mutes[i]), now)),
        next matches Some(end) ==> exists|i: int|
            0 <= i < mutes.len() && spec_mute_holds(Some(#[trigger] mutes[i]), now)
                && !spec_mute_holds(Some(mutes[i]), end),
{
}

/// QT-3, in values, for the mutes until 30, without an end, until 10 and until
/// 20: the next end is 10 at the time 0, 20 at 10, 30 at 29 and none at 30. No
/// mutes have none.
pub proof fn lemma_qt3_ends_in_values(mutes: Seq<Mute>)
    requires
        mutes.len() == 4,
        mutes[0] == Mute::Until(30),
        mutes[1] == Mute::Always,
        mutes[2] == Mute::Until(10),
        mutes[3] == Mute::Until(20),
    ensures
        spec_is_next_end(mutes, 0, Some(10)),
        !spec_is_next_end(mutes, 0, Some(20)),
        !spec_is_next_end(mutes, 0, None),
        spec_is_next_end(mutes, 9, Some(10)),
        spec_is_next_end(mutes, 10, Some(20)),
        spec_is_next_end(mutes, 29, Some(30)),
        spec_is_next_end(mutes, 30, None),
        spec_is_next_end(Seq::<Mute>::empty(), 0, None),
{
}

/// QT-4. Quiet hours as spans of a week that goes round: at a time of the day,
/// with a start and an end that are times of the day, they hold exactly when
/// they are on and the day is quiet as a whole, or a span of some day holds:
/// fewer minutes have passed since that day's start than from the start to the
/// next time the clock shows the end.
pub proof fn lemma_qt4_a_span_belongs_to_the_day_it_begins_on(hours: QuietHours, at: LocalTime)
    requires
        hours.from < 1440,
        hours.to < 1440,
        at.minute < 1440,
    ensures
        spec_quiet_hours_hold(hours, at) <==> hours.on && (hours.whole_days@[spec_place(at.day)]
            || exists|begins: int|
            0 <= begins < 7 && #[trigger] spec_span_of_the_week(hours, begins, at)),
{
}

/// QT-4, in values: 22:00 to 08:00, beginning on Mondays. It is quiet from
/// Monday 22:00 to before Tuesday 08:00, and at no other time: not on Monday
/// morning, which is Sunday's span, nor on Tuesday evening. With the hours off
/// nothing is quiet.
pub proof fn lemma_qt4_a_night_in_values(hours: QuietHours)
    requires
        hours.from == 1320,
        hours.to == 480,
        hours.days@[0],
        !hours.days@[1],
        !hours.days@[2],
        !hours.days@[3],
        !hours.days@[4],
        !hours.days@[5],
        !hours.days@[6],
        forall|i: int| 0 <= i < 7 ==> !(#[trigger] hours.whole_days@[i]),
    ensures
        hours.on ==> {
            &&& !spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Monday, minute: 0 })
            &&& !spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Monday, minute: 479 })
            &&& !spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Monday, minute: 1319 })
            &&& spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Monday, minute: 1320 })
            &&& spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Monday, minute: 1439 })
            &&& spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Tuesday, minute: 0 })
            &&& spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Tuesday, minute: 479 })
            &&& !spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Tuesday, minute: 480 })
            &&& !spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Tuesday, minute: 1320 })
            &&& !spec_quiet_hours_hold(hours, LocalTime { day: Weekday::Wednesday, minute: 0 })
        },
        !hours.on ==> !spec_quiet_hours_hold(
            hours,
            LocalTime { day: Weekday::Monday, minute: 1320 },
        ),
{
}

/// QT-4, in values: 13:00 to 14:00 on Sundays, a span within one day, holds
/// from 13:00 to before 14:00 and not on the Monday after. With equal times,
/// 08:00 and 08:00 on Sundays, nothing is quiet, neither at 08:00 nor before
/// nor after it.
pub proof fn lemma_qt4_a_day_and_no_span_in_values(noon: QuietHours, equal: QuietHours)
    requires
        noon.on,
        noon.from == 780,
        noon.to == 840,
        noon.days@[6],
        !noon.days@[0],
        forall|i: int| 0 <= i < 7 ==> !(#[trigger] noon.whole_days@[i]),
        equal == (QuietHours { from: 480, to: 480, ..noon }),
    ensures
        !spec_quiet_hours_hold(noon, LocalTime { day: Weekday::Sunday, minute: 779 }),
        spec_quiet_hours_hold(noon, LocalTime { day: Weekday::Sunday, minute: 780 }),
        spec_quiet_hours_hold(noon, LocalTime { day: Weekday::Sunday, minute: 839 }),
        !spec_quiet_hours_hold(noon, LocalTime { day: Weekday::Sunday, minute: 840 }),
        !spec_quiet_hours_hold(noon, LocalTime { day: Weekday::Monday, minute: 800 }),
        !spec_quiet_hours_hold(equal, LocalTime { day: Weekday::Sunday, minute: 479 }),
        !spec_quiet_hours_hold(equal, LocalTime { day: Weekday::Sunday, minute: 480 }),
        !spec_quiet_hours_hold(equal, LocalTime { day: Weekday::Sunday, minute: 481 }),
        !spec_quiet_hours_hold(equal, LocalTime { day: Weekday::Monday, minute: 0 }),
{
}

/// QT-4, in values, for D341's "quiet from 17:00 to 09:00 on workdays, and all
/// weekend": spans begin on Monday to Friday, and Saturday and Sunday are
/// whole days. Friday is quiet to before 09:00, by Thursday's span, and from
/// 17:00 on, and the weekend throughout. Monday morning before 09:00 is not
/// quiet, since its span would begin on Sunday. With Sunday among the days a
/// span begins on, it is, to before 09:00.
pub proof fn lemma_qt4_workdays_and_a_weekend_in_values(work: QuietHours, sunday: QuietHours)
    requires
        work.on,
        work.from == 1020,
        work.to == 540,
        work.days@[0],
        work.days@[1],
        work.days@[2],
        work.days@[3],
        work.days@[4],
        !work.days@[5],
        !work.days@[6],
        forall|i: int| 0 <= i < 5 ==> !(#[trigger] work.whole_days@[i]),
        work.whole_days@[5],
        work.whole_days@[6],
        sunday.on,
        sunday.from == 1020,
        sunday.to == 540,
        forall|i: int| 0 <= i < 5 ==> #[trigger] sunday.days@[i],
        !sunday.days@[5],
        sunday.days@[6],
        sunday.whole_days == work.whole_days,
    ensures
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Friday, minute: 539 }),
        !spec_quiet_hours_hold(work, LocalTime { day: Weekday::Friday, minute: 540 }),
        !spec_quiet_hours_hold(work, LocalTime { day: Weekday::Friday, minute: 1019 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Friday, minute: 1020 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Friday, minute: 1380 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Saturday, minute: 0 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Saturday, minute: 720 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Sunday, minute: 1380 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Sunday, minute: 1439 }),
        !spec_quiet_hours_hold(work, LocalTime { day: Weekday::Monday, minute: 0 }),
        !spec_quiet_hours_hold(work, LocalTime { day: Weekday::Monday, minute: 539 }),
        spec_quiet_hours_hold(work, LocalTime { day: Weekday::Monday, minute: 1020 }),
        spec_quiet_hours_hold(sunday, LocalTime { day: Weekday::Sunday, minute: 1380 }),
        spec_quiet_hours_hold(sunday, LocalTime { day: Weekday::Monday, minute: 0 }),
        spec_quiet_hours_hold(sunday, LocalTime { day: Weekday::Monday, minute: 539 }),
        !spec_quiet_hours_hold(sunday, LocalTime { day: Weekday::Monday, minute: 540 }),
{
}

/// QT-5. What is named is what has to go first. While the account's mute is
/// named, the room's mute and the hours change nothing. Once it is off, the
/// room's mute is named if it holds, and the hours then change nothing. An
/// ended mute is as none.
pub proof fn lemma_qt5_what_is_named_goes_first(
    facts: QuietFacts,
    room: Option<Mute>,
    hours: QuietHours,
)
    ensures
        spec_quiet_reason(facts) matches Some(Quiet::AccountMuted(_)) ==> spec_quiet_reason(
            QuietFacts { room, hours, ..facts },
        ) == spec_quiet_reason(facts),
        spec_quiet_reason(facts) matches Some(Quiet::RoomMuted(_)) ==> spec_quiet_reason(
            QuietFacts { hours, ..facts },
        ) == spec_quiet_reason(facts),
        spec_quiet_reason(facts) == Some(Quiet::QuietHours) ==> spec_quiet_reason(
            QuietFacts { account: None, room: None, ..facts },
        ) == Some(Quiet::QuietHours),
        !(spec_quiet_reason(QuietFacts { account: None, ..facts }) matches Some(
            Quiet::AccountMuted(_),
        )),
        facts.room matches Some(Mute::Until(end)) ==> (end <= facts.now ==> spec_quiet_reason(facts)
            == spec_quiet_reason(QuietFacts { room: None, ..facts })),
        facts.account matches Some(Mute::Until(end)) ==> (end <= facts.now ==> spec_quiet_reason(
            facts,
        ) == spec_quiet_reason(QuietFacts { account: None, ..facts })),
        // In values: at the time 5 with a mute of both, until 6 and until 9.
        ({
            let both = QuietFacts {
                account: Some(Mute::Until(6)),
                room: Some(Mute::Until(9)),
                now: 5,
                ..facts
            };
            &&& spec_quiet_reason(both) == Some(Quiet::AccountMuted(Mute::Until(6)))
            &&& spec_quiet_reason(QuietFacts { now: 6, ..both }) == Some(
                Quiet::RoomMuted(Mute::Until(9)),
            )
        }),
{
}

/// QT-6. Quiet only takes away. What is shown, new or merged, is what the
/// notification decision shows, and nothing it silences is shown. With no mute
/// and quiet hours off the answer is the decision's. The quiet named is
/// [`quiet_reason`]'s, and it is named only where the decision would have
/// shown something.
pub proof fn lemma_qt6_quiet_only_takes_away(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
    quiet: QuietFacts,
)
    ensures
        ({
            let decided = spec_notify(ev, s, own, already);
            let answer = spec_decide_with_quiet(ev, s, own, already, quiet);
            let loud = spec_decide_with_quiet(
                ev,
                s,
                own,
                already,
                QuietFacts {
                    room: None,
                    account: None,
                    hours: QuietHours { on: false, ..quiet.hours },
                    ..quiet
                },
            );
            &&& decided matches AnswerModel::Show(n) ==> loud == QuietAnswerModel::Show(n)
            &&& decided matches AnswerModel::Merge(n) ==> loud == QuietAnswerModel::Merge(n)
            &&& decided matches AnswerModel::Silent(r) ==> loud == QuietAnswerModel::Silent(
                Reason::Rule(r),
            )
            &&& decided is Silent ==> answer == loud
            &&& answer == loud || (answer matches QuietAnswerModel::Silent(Reason::Quiet(_)))
            &&& answer matches QuietAnswerModel::Silent(Reason::Quiet(reason)) ==> !(
            decided is Silent) && spec_quiet_reason(quiet) == Some(reason)
        }),
{
}

/// QT-8. What was decided is the answer: neither who sent the message nor the
/// push rule that matches it now changes it. And in values, for a message
/// nothing was decided for.
pub proof fn lemma_qt8_what_was_decided_wins(outcome: Outcome, own: bool, rule: PushRule)
    ensures
        spec_why_message(MessageFacts { own, decided: Some(outcome), rule }) == match outcome {
            Outcome::Shown => Why::Notified,
            Outcome::Silent(reason) => Why::Silent(reason),
        },
        spec_why_message(MessageFacts { own: true, decided: None, rule: PushRule::Notifies })
            == Why::Own,
        spec_why_message(MessageFacts { own: true, decided: None, rule: PushRule::Unknown })
            == Why::Own,
        spec_why_message(MessageFacts { own: false, decided: None, rule: PushRule::Notifies })
            == Why::NotNew,
        spec_why_message(MessageFacts { own: false, decided: None, rule: PushRule::Unknown })
            == Why::Unknown,
        spec_why_message(MessageFacts { own: false, decided: None, rule: PushRule::NoRule })
            == Why::Rule(PushRule::NoRule),
        spec_why_message(
            MessageFacts { own: false, decided: None, rule: PushRule::RoomMentionsOnly },
        ) == Why::Rule(PushRule::RoomMentionsOnly),
{
}

/// QT-9. The answer for a room agrees with the decision for a message in it.
/// Take an event the push rules let through, which is no thread reply, not
/// from an own account's user that is held back, and named by no notification
/// shown. Where the push rules may let the room's messages through, it is
/// shown exactly when the answer for the room is not `Silent`, as a new
/// notification; and it is silent for a reason exactly when that reason is the
/// answer for the room.
pub proof fn lemma_qt9_the_outlook_agrees_with_the_decision(
    push: RoomPush,
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
    quiet: QuietFacts,
)
    requires
        push is Every || push is Mentions || push is Unknown,
        ev.push_notify,
        ev.thread is None,
        !own.contains(ev.sender) || s.from_own_accounts,
        forall|i: int| 0 <= i < already.len() ==> (#[trigger] already[i]).event != ev.event,
    ensures
        ({
            let outlook = spec_room_outlook(push, s, quiet);
            let answer = spec_decide_with_quiet(ev, s, own, already, quiet);
            &&& answer is Show <==> outlook is Every || outlook is Mentions || outlook is Unknown
            &&& answer matches QuietAnswerModel::Silent(reason) ==> outlook == Outlook::Silent(
                reason,
            )
            &&& outlook matches Outlook::Silent(reason) ==> answer == QuietAnswerModel::Silent(
                reason,
            )
            &&& !(answer is Merge)
        }),
{
}

/// QT-9. Push rules that let nothing through: the answer for the room is the
/// same whatever the settings and quiet are, and an event the push rules do
/// not let through is silent for them, whatever else would silence it.
pub proof fn lemma_qt9_the_push_rules_come_first(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
    quiet: QuietFacts,
)
    ensures
        spec_room_outlook(RoomPush::Nothing, s, quiet) == Outlook::Off(RoomPush::Nothing),
        spec_room_outlook(RoomPush::AllOff, s, quiet) == Outlook::Off(RoomPush::AllOff),
        !ev.push_notify ==> spec_decide_with_quiet(ev, s, own, already, quiet)
            == QuietAnswerModel::Silent(Reason::Rule(Silence::PushRules)),
{
}

/// QT-9. Push rules that are not known hide no silence: what silences a room
/// whose push rules let everything through is the answer for it with unknown
/// ones too, and where nothing does the answer is that it is not known.
pub proof fn lemma_qt9_unknown_push_rules_hide_no_silence(s: NotifySettings, quiet: QuietFacts)
    ensures
        ({
            let every = spec_room_outlook(RoomPush::Every, s, quiet);
            let mentions = spec_room_outlook(RoomPush::Mentions, s, quiet);
            let unknown = spec_room_outlook(RoomPush::Unknown, s, quiet);
            &&& every is Silent || (every is Every && mentions is Mentions && unknown is Unknown)
            &&& every is Silent ==> unknown == every && mentions == every
        }),
{
}

} // verus!
