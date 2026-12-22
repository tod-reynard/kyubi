// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Quiet and its reasons: whether a timed mute or quiet hours silence what
//! the notification decision would show, which highlights a mute leaves out
//! of the total, and why a message or a room does or does not notify.
//!
//! Component 101 of [verification.md](../../../docs/verification.md),
//! properties QT-1 to QT-12 (D340 to D342). It wraps component 10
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
//! - [`why_message`] and [`room_outlook`] answer "Does this notify?", from
//!   the outcome [`keep_outcome`] keeps of an event decided twice, and from
//!   what [`classify_rule`] and [`classify_room`] say the push rules mean.
//!
//! Times are milliseconds since the Unix epoch by this machine's wall clock,
//! never by the executor clock of [`dnd_holds`]. The user or the system can
//! set it back; every answer is about the time it is given. The local day and
//! minute are the shell's, from the same clock.
//!
//! [`decide_notification`]: crate::notify::decide_notification
//! [`account_counts`]: crate::notify::account_counts
//! [`dnd_holds`]: crate::notify::dnd_holds
use crate::notify::{
    self, EventFacts, Notification, NotificationModel, NotifyAnswer, NotifySettings, Shown, Silence,
};
#[cfg(verus_only)]
use crate::notify::{
    AccountCounts, AnswerModel, EventModel, lemma_nt1_an_event_that_is_no_exception,
    lemma_nt1_shown_only_when_allowed, lemma_nt5_totals, lemma_nt18_the_total_is_over_every_room,
    spec_account_counts, spec_capped, spec_notify, spec_sum, spec_unmuted_highlights,
};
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
/// timed mute, then the room's, then quiet hours, which do not hold where the
/// local time is not known.
pub closed spec fn spec_quiet_reason(facts: QuietFacts) -> Option<Quiet> {
    if spec_mute_holds(facts.account, facts.now) {
        Some(Quiet::AccountMuted(facts.account->0))
    } else if spec_mute_holds(facts.room, facts.now) {
        Some(Quiet::RoomMuted(facts.room->0))
    } else if facts.at is Some && spec_quiet_hours_hold(facts.hours, facts.at->0) {
        Some(Quiet::QuietHours)
    } else {
        None
    }
}

/// QT-6. A reason of the notification decision as it is named here: disabled
/// notifications are "do not disturb" while that is on, since it is what turns
/// them off for the session (D342).
pub closed spec fn spec_named_silence(reason: Silence, s: NotifySettings) -> Silence {
    if reason is Disabled && s.do_not_disturb {
        Silence::DoNotDisturb
    } else {
        reason
    }
}

/// QT-6. The notification decision with quiet: what the decision silences keeps
/// its reason, as `spec_named_silence` names it, and what it would show is
/// silent while something is quiet.
pub closed spec fn spec_decide_with_quiet(
    ev: EventModel,
    s: NotifySettings,
    own: Seq<u64>,
    already: Seq<Shown>,
    quiet: QuietFacts,
) -> QuietAnswerModel {
    match spec_notify(ev, s, own, already) {
        AnswerModel::Silent(reason) => QuietAnswerModel::Silent(
            Reason::Rule(spec_named_silence(reason, s)),
        ),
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
                PushRule::Notifies => Why::NeverDecided,
                rule => Why::Rule(rule),
            }
        },
    }
}

/// QT-11. The outcome kept of an event that is decided again: that it was
/// shown, once it was, and otherwise the first.
pub closed spec fn spec_keep_outcome(kept: Option<Outcome>, new: Outcome) -> Outcome {
    match (kept, new) {
        (None, _) => new,
        (_, Outcome::Shown) => Outcome::Shown,
        (Some(first), _) => first,
    }
}

/// QT-12. What the push rule that matches a message means.
pub closed spec fn spec_classify_rule(rule: Option<RuleFacts>) -> PushRule {
    match rule {
        None => PushRule::NoRule,
        Some(rule) => if rule.notifies {
            PushRule::Notifies
        } else {
            match (rule.known, rule.kind) {
                (KnownRule::Master, _) => PushRule::AllOff,
                (_, RuleKind::Room) => PushRule::RoomMentionsOnly,
                (_, RuleKind::Sender) => PushRule::SenderMuted,
                (_, RuleKind::Override) if rule.names_the_room => PushRule::RoomMuted,
                (KnownRule::Notice, _) => PushRule::Notice,
                (KnownRule::Edit, _) => PushRule::Edit,
                (KnownRule::Reaction, _) => PushRule::Reaction,
                (KnownRule::Membership, _) => PushRule::Membership,
                (KnownRule::Other, _) => PushRule::Other,
            }
        },
    }
}

/// QT-12. What an account's push rules let through of a room.
pub closed spec fn spec_classify_room(
    all_off: Option<bool>,
    room: Option<RoomMode>,
    default: Option<RoomMode>,
) -> RoomPush {
    let mode = if room is Some {
        room
    } else {
        default
    };
    match (all_off, mode) {
        (None, _) => RoomPush::Unknown,
        (Some(true), _) => RoomPush::AllOff,
        (_, None) => RoomPush::Unknown,
        (_, Some(RoomMode::Every)) => RoomPush::Every,
        (_, Some(RoomMode::Mentions)) => RoomPush::Mentions,
        (_, Some(RoomMode::Nothing)) => RoomPush::Nothing,
    }
}

/// QT-12. The mode one push rule sets for the room of the message it matches,
/// as matrix-sdk 0.20.1 reads a room's own mode; for the lemma.
pub closed spec fn spec_mode_set_by(rule: RuleFacts) -> Option<RoomMode> {
    if rule.kind is Override && rule.names_the_room && !rule.notifies {
        Some(RoomMode::Nothing)
    } else if rule.kind is Room {
        Some(
            if rule.notifies {
                RoomMode::Every
            } else {
                RoomMode::Mentions
            },
        )
    } else {
        None
    }
}

/// QT-9. What of the settings and of quiet silences every event of a room
/// that is no exception to them: the settings in the notification decision's
/// order and by QT-6's names, then quiet.
pub closed spec fn spec_silences_all(s: NotifySettings, quiet: QuietFacts) -> Option<Reason> {
    if !s.enabled {
        Some(Reason::Rule(spec_named_silence(Silence::Disabled, s)))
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
/// nothing through come first, then settings that are not known, then what
/// silences everything, then what the push rules let through.
pub closed spec fn spec_room_outlook(
    push: RoomPush,
    s: Option<NotifySettings>,
    quiet: QuietFacts,
) -> Outlook {
    if push is Nothing || push is AllOff {
        Outlook::Off(push)
    } else if s is None {
        Outlook::Unknown
    } else {
        match spec_silences_all(s->0, quiet) {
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
    /// `notifications.quiet_days`: the days a span begins on, Monday first.
    pub days: [bool; 7],
    /// `notifications.quiet_whole_days`: the days quiet from midnight to
    /// midnight, Monday first.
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
    /// Now, in milliseconds since the Unix epoch by the wall clock, never by
    /// the executor clock of [`dnd_holds`](crate::notify::dnd_holds).
    pub now: u64,
    /// Now, by local time. `None` where the machine's time zone is not known.
    pub at: Option<LocalTime>,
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

/// The push rule that matches a message now, by [`classify_rule`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PushRule {
    /// The push rules, or the message, could not be read. The shell says so;
    /// [`classify_rule`] never does.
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

/// The kind of a push rule, in the order the kinds are asked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RuleKind {
    /// Asked before every other.
    Override,
    /// For the text of a message.
    Content,
    /// Asked after the rules for the text (MSC4306).
    PostContent,
    /// For a room.
    Room,
    /// For a sender.
    Sender,
    /// Asked last.
    Underride,
}

/// The predefined push rules that have a reason of their own, by rule ID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KnownRule {
    /// `.m.rule.master`.
    Master,
    /// `.m.rule.suppress_notices`.
    Notice,
    /// `.m.rule.suppress_edits`.
    Edit,
    /// `.m.rule.reaction`.
    Reaction,
    /// `.m.rule.member_event`.
    Membership,
    /// Any other rule.
    Other,
}

/// The push rule that matches a message.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RuleFacts {
    /// Its kind.
    pub kind: RuleKind,
    /// Which rule it is.
    pub known: KnownRule,
    /// Whether one of its conditions asks for the message's room by its ID.
    /// Its rule ID does not say so.
    pub names_the_room: bool,
    /// Whether its actions notify.
    pub notifies: bool,
}

/// What push rules let through of a room, as matrix-sdk reads a mode.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomMode {
    /// Every message.
    Every,
    /// Mentions and keywords.
    Mentions,
    /// Nothing.
    Nothing,
}

/// What is known of a message whose notification is asked about.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MessageFacts {
    /// Whether the asked account sent it.
    pub own: bool,
    /// What was decided for the account, if anything was, as
    /// [`keep_outcome`] keeps it.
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
    /// A push rule would notify, and kyubi did not decide about the message as
    /// a new one. It claims no cause.
    NeverDecided,
    /// It is not known.
    Unknown,
}

/// What an account's push rules let through of a room's ordinary messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RoomPush {
    /// They are not known.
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
    /// It is not known: a setting could not be read, or nothing here silences
    /// the room and its push rules are not known.
    Unknown,
}

/// The mute itself while it holds, and `None` otherwise (QT-1).
fn holding(mute: Option<Mute>, now: u64) -> (held: Option<Mute>)
    ensures
        held == if spec_mute_holds(mute, now) {
            mute
        } else {
            None
        },
{
    if mute_holds(mute, now) {
        mute
    } else {
        None
    }
}

/// Starts a mute of a length at `now`, in milliseconds since the Unix epoch.
///
/// QT-2: the mute ends the given minutes after `now`, at the given time, or
/// not at all. An end past the largest time is held there, never wrapped. A
/// length that would not hold even now (0 minutes, a time that is not after
/// `now`) gives `None`: then nothing is to be changed, and a mute that is
/// there already stays. The function has no precondition and never panics.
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
    let mute = match length {
        Length::Always => Mute::Always,
        Length::At(end) => Mute::Until(end),
        // An end past the largest time is held there.
        Length::Minutes(minutes) => Mute::Until(now.saturating_add(minutes.saturating_mul(60_000))),
    };
    holding(Some(mute), now)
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
    match mute {
        None => false,
        Some(Mute::Always) => true,
        Some(Mute::Until(end)) => now < end,
    }
}

/// The end of a mute that holds at `now` and has one (QT-3).
fn end_to_come(mute: Mute, now: u64) -> (end: Option<u64>)
    ensures
        forall|other: u64| #[trigger] spec_ends_at(mute, now, other) <==> end == Some(other),
{
    match mute {
        Mute::Until(end) if now < end => Some(end),
        _ => None,
    }
}

/// The earlier of an end and the earliest one found so far, if any (QT-3).
fn earlier(found: Option<u64>, end: u64) -> (first: u64)
    ensures
        first == end || found == Some(first),
        first <= end,
        found matches Some(other) ==> first <= other,
{
    match found {
        Some(other) if other < end => other,
        _ => end,
    }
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
    let mut next: Option<u64> = None;
    let mut at: usize = 0;
    while at < mutes.len()
        invariant
            at <= mutes@.len(),
            next matches Some(end) ==> exists|i: int|
                0 <= i < at && spec_ends_at(#[trigger] mutes@[i], now, end),
            forall|i: int, other: u64|
                0 <= i < at && #[trigger] spec_ends_at(mutes@[i], now, other) ==> (
                next matches Some(end) && end <= other),
        decreases mutes@.len() - at,
    {
        if let Some(end) = end_to_come(mutes[at], now) {
            next = Some(earlier(next, end));
        }
        at += 1;
    }
    // Every end to come is one the loop has seen.
    assert forall|i: int|
        0 <= i < mutes@.len() && #[trigger] mutes@[i] is Until && now < mutes@[i]->0 implies (
    next matches Some(end) && end <= mutes@[i]->0) by {
        assert(spec_ends_at(mutes@[i], now, mutes@[i]->0));
    }
    next
}

/// A weekday's place in the lists of days: Monday is 0 (QT-4).
fn place(day: Weekday) -> (place: usize)
    ensures
        place == spec_place(day),
        place < 7,
{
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

/// The place of the day before: Sunday's for Monday (QT-4).
fn place_before(day: Weekday) -> (before: usize)
    ensures
        before == spec_place_before(day),
        before < 7,
{
    match place(day) {
        0 => 6,
        today => today - 1,
    }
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
    let today = place(at.day);
    let before = place_before(at.day);
    let night = hours.to < hours.from;
    let todays_span = hours.days[today] && hours.from <= at.minute && (night || at.minute
        < hours.to);
    let yesterdays_span = hours.days[before] && night && at.minute < hours.to;
    hours.on && (hours.whole_days[today] || todays_span || yesterdays_span)
}

/// What makes an (account, room) quiet now, or `None` where nothing does.
///
/// QT-5: the first that holds of the account's timed mute, the room's and
/// quiet hours. A mute is named with its end as it was given. Quiet hours do
/// not hold where the local time is not known. The function has no
/// precondition and never panics.
pub fn quiet_reason(facts: &QuietFacts) -> (reason: Option<Quiet>)
    ensures
        reason == spec_quiet_reason(*facts),
        // Nothing is named that does not hold.
        reason matches Some(Quiet::AccountMuted(mute)) ==> facts.account == Some(mute) && (
        mute matches Mute::Until(end) ==> facts.now < end),
        reason matches Some(Quiet::RoomMuted(mute)) ==> facts.room == Some(mute) && (
        mute matches Mute::Until(end) ==> facts.now < end),
        reason == Some(Quiet::QuietHours) ==> facts.hours.on && facts.at is Some,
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
        facts.account is None && facts.room is None && facts.at is None ==> reason is None,
        facts.at matches Some(at) ==> (facts.account is None && facts.room is None ==> reason
            == if spec_quiet_hours_hold(facts.hours, at) {
            Some(Quiet::QuietHours)
        } else {
            None
        }),
{
    if let Some(mute) = holding(facts.account, facts.now) {
        Some(Quiet::AccountMuted(mute))
    } else if let Some(mute) = holding(facts.room, facts.now) {
        Some(Quiet::RoomMuted(mute))
    } else {
        match facts.at {
            Some(at) if quiet_hours_hold(&facts.hours, at) => Some(Quiet::QuietHours),
            _ => None,
        }
    }
}

/// A reason of the notification decision as it is named here (QT-6).
fn named_silence(reason: Silence, s: NotifySettings) -> (named: Silence)
    ensures
        named == spec_named_silence(reason, s),
{
    match reason {
        Silence::Disabled if s.do_not_disturb => Silence::DoNotDisturb,
        _ => reason,
    }
}

/// Decides whether an event one account received produces a notification, and
/// which, with quiet. The first four arguments are
/// [`decide_notification`](crate::notify::decide_notification)'s, and `quiet`
/// holds the mutes and quiet hours of the event's (account, room) and the time
/// now. `s.muted` is `notifications.muted` alone, never [`account_is_muted`]'s
/// answer, which would name a timed mute as the lasting one.
///
/// - QT-6: what the notification decision silences stays silent for its
///   reason, except that disabled notifications are named "do not disturb"
///   while `s.do_not_disturb` is set. What it would show, new or merged, is
///   shown exactly as it says when nothing is quiet ([`quiet_reason`]), and
///   is silent for the quiet that holds otherwise.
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
        // A reason of the decision is the decision's, and it is kept, but that
        // "do not disturb" is named as itself.
        spec_notify(ev@, s, own@, already@) matches AnswerModel::Silent(reason) ==> (!(
        reason is Disabled) || !s.do_not_disturb ==> answer@ == QuietAnswerModel::Silent(
            Reason::Rule(reason),
        )),
        spec_notify(ev@, s, own@, already@) == AnswerModel::Silent(Silence::Disabled)
            && s.do_not_disturb ==> answer@ == QuietAnswerModel::Silent(
            Reason::Rule(Silence::DoNotDisturb),
        ),
        answer@ matches QuietAnswerModel::Silent(Reason::Rule(_)) ==> spec_notify(
            ev@,
            s,
            own@,
            already@,
        ) is Silent,
        // Nothing is shown while a mute holds.
        quiet.account == Some(Mute::Always) || quiet.room == Some(Mute::Always)
            ==> answer is Silent,
        quiet.account matches Some(Mute::Until(end)) ==> (quiet.now < end ==> answer is Silent),
        quiet.room matches Some(Mute::Until(end)) ==> (quiet.now < end ==> answer is Silent),
        // Without mutes, and with quiet hours off or the local time not known,
        // only the decision silences.
        quiet.account is None && quiet.room is None && (!quiet.hours.on || quiet.at is None) ==> !(
        answer@ matches QuietAnswerModel::Silent(Reason::Quiet(_))),
{
    match notify::decide_notification(ev, s, own, already) {
        NotifyAnswer::Silent(reason) => QuietAnswer::Silent(Reason::Rule(named_silence(reason, s))),
        NotifyAnswer::Show(notification) => match quiet_reason(quiet) {
            Some(reason) => QuietAnswer::Silent(Reason::Quiet(reason)),
            None => QuietAnswer::Show(notification),
        },
        NotifyAnswer::Merge(notification) => match quiet_reason(quiet) {
            Some(reason) => QuietAnswer::Silent(Reason::Quiet(reason)),
            None => QuietAnswer::Merge(notification),
        },
    }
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
    let mut counted: Vec<u64> = Vec::new();
    let mut at: usize = 0;
    while at < rooms.len()
        invariant
            at <= rooms@.len(),
            counted@.len() == at,
            forall|i: int| 0 <= i < at ==> #[trigger] counted@[i] == spec_counted(rooms@[i], now),
        decreases rooms@.len() - at,
    {
        let room = rooms[at];
        let count = if mute_holds(room.mute, now) {
            0
        } else {
            room.highlights
        };
        counted.push(count);
        at += 1;
    }
    counted
}

/// Whether an account counts as muted for the total: `setting` is
/// `notifications.muted`, and `mute` its timed mute.
///
/// QT-7: it is while either holds. The answer is for
/// [`account_counts`](crate::notify::account_counts) alone, never for the
/// `muted` of the settings a decision takes. The function has no precondition
/// and never panics.
pub fn account_is_muted(setting: bool, mute: Option<Mute>, now: u64) -> (muted: bool)
    ensures
        muted == spec_account_is_muted(setting, mute, now),
        setting ==> muted,
        mute is None ==> muted == setting,
        mute == Some(Mute::Always) ==> muted,
        mute matches Some(Mute::Until(end)) ==> (now < end ==> muted),
        mute matches Some(Mute::Until(end)) ==> (now >= end ==> muted == setting),
{
    setting || mute_holds(mute, now)
}

/// The outcome to keep of an event for an account, from the one kept so far
/// and the one just decided.
///
/// QT-11: the first, except that an event that was shown stays shown. The
/// function has no precondition and never panics.
pub fn keep_outcome(kept: Option<Outcome>, new: Outcome) -> (outcome: Outcome)
    ensures
        outcome == spec_keep_outcome(kept, new),
        kept is None ==> outcome == new,
        outcome == Outcome::Shown <==> kept == Some(Outcome::Shown) || new == Outcome::Shown,
        kept matches Some(Outcome::Silent(reason)) ==> (new is Silent ==> outcome
            == Outcome::Silent(reason)),
{
    match (kept, new) {
        (Some(first), Outcome::Silent(_)) => first,
        _ => new,
    }
}

/// What the push rule that matches a message means; `None` where none does.
///
/// QT-12: one that notifies, whichever it is, or else why it says nothing: the
/// account's master rule, a rule of the room or of the sender, or one of four
/// predefined rules. The answer is never `Unknown`. The function has no
/// precondition and never panics.
pub fn classify_rule(rule: Option<RuleFacts>) -> (meaning: PushRule)
    ensures
        meaning == spec_classify_rule(rule),
        !(meaning is Unknown),
        meaning is NoRule <==> rule is None,
        meaning is Notifies <==> rule is Some && rule->0.notifies,
        // The master rule, whatever else is said of it.
        meaning is AllOff <==> rule is Some && !rule->0.notifies && rule->0.known is Master,
        // The user's own rules: only an override mutes the room.
        meaning is RoomMuted <==> rule is Some && !rule->0.notifies && !(rule->0.known is Master)
            && rule->0.kind is Override && rule->0.names_the_room,
        meaning is RoomMentionsOnly <==> rule is Some && !rule->0.notifies && !(
        rule->0.known is Master) && rule->0.kind is Room,
        meaning is SenderMuted <==> rule is Some && !rule->0.notifies && !(rule->0.known is Master)
            && rule->0.kind is Sender,
        // The predefined rules, each as itself.
        meaning is Notice ==> rule->0.known is Notice,
        meaning is Edit ==> rule->0.known is Edit,
        meaning is Reaction ==> rule->0.known is Reaction,
        meaning is Membership ==> rule->0.known is Membership,
        meaning is Other ==> rule->0.known is Other,
{
    match rule {
        None => PushRule::NoRule,
        Some(rule) if rule.notifies => PushRule::Notifies,
        Some(rule) => match (rule.known, rule.kind) {
            (KnownRule::Master, _) => PushRule::AllOff,
            (_, RuleKind::Room) => PushRule::RoomMentionsOnly,
            (_, RuleKind::Sender) => PushRule::SenderMuted,
            (_, RuleKind::Override) if rule.names_the_room => PushRule::RoomMuted,
            (KnownRule::Notice, _) => PushRule::Notice,
            (KnownRule::Edit, _) => PushRule::Edit,
            (KnownRule::Reaction, _) => PushRule::Reaction,
            (KnownRule::Membership, _) => PushRule::Membership,
            (KnownRule::Other, _) => PushRule::Other,
        },
    }
}

/// What a mode lets through of a room (QT-12).
fn let_through_by(mode: RoomMode) -> (push: RoomPush)
    ensures
        push is Every <==> mode is Every,
        push is Mentions <==> mode is Mentions,
        push is Nothing <==> mode is Nothing,
        !(push is Unknown) && !(push is AllOff),
{
    match mode {
        RoomMode::Every => RoomPush::Every,
        RoomMode::Mentions => RoomPush::Mentions,
        RoomMode::Nothing => RoomPush::Nothing,
    }
}

/// What an account's push rules let through of a room's ordinary messages.
/// `all_off` says whether the master rule turns every notification off, `room`
/// is the mode the user set for the room, `None` for none, and `default` the
/// mode of rooms like it. `all_off` is `None` where the push rules could not
/// be read, and `default` where it is not known.
///
/// QT-12: the master rule comes first, then the room's own mode, then the
/// default; where one of them is needed and not known, neither is the answer.
/// The function has no precondition and never panics.
pub fn classify_room(
    all_off: Option<bool>,
    room: Option<RoomMode>,
    default: Option<RoomMode>,
) -> (push: RoomPush)
    ensures
        push == spec_classify_room(all_off, room, default),
        push is AllOff <==> all_off == Some(true),
        // The room's own mode, whatever the default.
        all_off == Some(false) && room == Some(RoomMode::Every) ==> push is Every,
        all_off == Some(false) && room == Some(RoomMode::Mentions) ==> push is Mentions,
        all_off == Some(false) && room == Some(RoomMode::Nothing) ==> push is Nothing,
        // The default, where it has none.
        push is Every ==> room == Some(RoomMode::Every) || (room is None && default == Some(
            RoomMode::Every,
        )),
        push is Mentions ==> room == Some(RoomMode::Mentions) || (room is None && default == Some(
            RoomMode::Mentions,
        )),
        push is Nothing ==> room == Some(RoomMode::Nothing) || (room is None && default == Some(
            RoomMode::Nothing,
        )),
        // What is needed and not known.
        push is Unknown <==> all_off is None || (all_off == Some(false) && room is None
            && default is None),
{
    match (all_off, room, default) {
        (Some(true), _, _) => RoomPush::AllOff,
        (Some(false), Some(mode), _) | (Some(false), None, Some(mode)) => let_through_by(mode),
        (None, _, _) | (Some(false), None, None) => RoomPush::Unknown,
    }
}

/// Says why a message did or did not notify the account it is asked for.
///
/// QT-8: what was decided when it came is the answer, whatever else is true.
/// Where nothing was, a message the account sent itself is its own, and for any
/// other the push rule that matches it now is the answer: one that says nothing
/// is the reason, one that would notify means that kyubi did not decide about
/// the message as a new one, without saying why, and where the rule is not
/// known neither is the reason. The function has no precondition and never
/// panics.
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
        why == Why::NeverDecided <==> facts.decided is None && !facts.own && facts.rule is Notifies,
        why matches Why::Rule(rule) ==> rule == facts.rule && !(rule is Unknown) && !(
        rule is Notifies),
{
    match facts.decided {
        Some(Outcome::Shown) => Why::Notified,
        Some(Outcome::Silent(reason)) => Why::Silent(reason),
        None if facts.own => Why::Own,
        None => match facts.rule {
            PushRule::Unknown => Why::Unknown,
            PushRule::Notifies => Why::NeverDecided,
            rule => Why::Rule(rule),
        },
    }
}

/// Says whether a new message in a room would notify now. `push` is what the
/// account's push rules let through of the room, by [`classify_room`], `s` the
/// settings resolved for the (account, room), `None` where one of them or of
/// quiet hours' could not be read, and `quiet` its mutes and quiet hours.
/// `s.muted` is `notifications.muted` alone, never [`account_is_muted`]'s
/// answer.
///
/// QT-9: push rules that let nothing through come first. Then settings that
/// could not be read leave the answer unknown. Then the first of the
/// settings and of quiet that silences everything there, whatever the push
/// rules are, also where they are not known. Where nothing does, the answer is
/// what the push rules let through. So it agrees with
/// [`decide_with_quiet`]: an event the push rules let through, which is no
/// thread reply, not from an own account and not named already, is shown
/// exactly where the answer is not `Silent`, and is silent for the same reason
/// where it is. The function has no precondition and never panics.
pub fn room_outlook(push: RoomPush, s: Option<NotifySettings>, quiet: &QuietFacts) -> (outlook:
    Outlook)
    ensures
        outlook == spec_room_outlook(push, s, *quiet),
        // The push rules first.
        push is Nothing ==> outlook == Outlook::Off(RoomPush::Nothing),
        push is AllOff ==> outlook == Outlook::Off(RoomPush::AllOff),
        outlook is Off ==> push is Nothing || push is AllOff,
        // Then settings that are not known.
        !(outlook is Off) && s is None ==> outlook is Unknown,
        // Then the settings, in the decision's order, with "do not disturb"
        // named as itself.
        s matches Some(set) ==> (!(outlook is Off) && !set.enabled && !set.do_not_disturb
            ==> outlook == Outlook::Silent(Reason::Rule(Silence::Disabled))),
        s matches Some(set) ==> (!(outlook is Off) && !set.enabled && set.do_not_disturb ==> outlook
            == Outlook::Silent(Reason::Rule(Silence::DoNotDisturb))),
        s matches Some(set) ==> (!(outlook is Off) && set.enabled && set.muted ==> outlook
            == Outlook::Silent(Reason::Rule(Silence::Muted))),
        s matches Some(set) ==> (!(outlook is Off) && set.enabled && !set.muted
            && set.do_not_disturb ==> outlook == Outlook::Silent(
            Reason::Rule(Silence::DoNotDisturb),
        )),
        // Then quiet, for its own reason.
        s matches Some(set) ==> (!(outlook is Off) && set.enabled && !set.muted
            && !set.do_not_disturb ==> match spec_quiet_reason(*quiet) {
            Some(reason) => outlook == Outlook::Silent(Reason::Quiet(reason)),
            None => !(outlook is Silent),
        }),
        // Then what the push rules let through, as it was given.
        outlook is Every ==> push is Every,
        outlook is Mentions ==> push is Mentions,
        outlook is Unknown ==> push is Unknown || s is None,
{
    match (push, s) {
        (RoomPush::Nothing | RoomPush::AllOff, _) => Outlook::Off(push),
        (_, None) => Outlook::Unknown,
        (_, Some(s)) => if !s.enabled {
            Outlook::Silent(Reason::Rule(named_silence(Silence::Disabled, s)))
        } else if s.muted {
            Outlook::Silent(Reason::Rule(Silence::Muted))
        } else if s.do_not_disturb {
            Outlook::Silent(Reason::Rule(Silence::DoNotDisturb))
        } else {
            match (quiet_reason(quiet), push) {
                (Some(reason), _) => Outlook::Silent(Reason::Quiet(reason)),
                (None, RoomPush::Every) => Outlook::Every,
                (None, RoomPush::Mentions) => Outlook::Mentions,
                (None, _) => Outlook::Unknown,
            }
        },
    }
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
    assert forall|i: int| 0 <= i < mutes.len() implies (spec_mute_holds(
        Some(#[trigger] mutes[i]),
        t,
    ) <==> spec_mute_holds(Some(mutes[i]), now)) by {
        if let Mute::Until(other) = mutes[i] {
            assert(spec_ends_at(mutes[i], now, other) <==> now < other);
        }
    }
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
    // No other end than the three there are.
    assert forall|i: int, now: u64, other: u64|
        0 <= i < mutes.len() && #[trigger] spec_ends_at(mutes[i], now, other) implies now < other
        && (other == 30 || other == 10 || other == 20) by {
        assert(i == 0 || i == 1 || i == 2 || i == 3);
    }
    // Each end while it is to come.
    assert(spec_ends_at(mutes[2], 0, 10));
    assert(spec_ends_at(mutes[2], 9, 10));
    assert(spec_ends_at(mutes[3], 10, 20));
    assert(spec_ends_at(mutes[0], 29, 30));
}

/// QT-4. The span that begins on a day holds at a time of the week exactly
/// when that day is today and today's span holds, or it is the day before and
/// yesterday's does.
proof fn lemma_a_span_of_the_week_is_todays_or_yesterdays(
    hours: QuietHours,
    begins: int,
    at: LocalTime,
)
    requires
        hours.from < 1440,
        hours.to < 1440,
        at.minute < 1440,
        0 <= begins < 7,
    ensures
        spec_span_of_the_week(hours, begins, at) <==> (begins == spec_place(at.day)
            && spec_todays_span(hours, at)) || (begins == spec_place_before(at.day)
            && spec_yesterdays_span(hours, at)),
{
    let today = spec_place(at.day);
    let passed = (today * 1440 + at.minute) - (begins * 1440 + hours.from);
    // The days since that one, and the minutes since its start.
    let days = if begins <= today {
        today - begins
    } else {
        today - begins + 7
    };
    let since = days * 1440 + at.minute - hours.from;
    assert(passed % 10080 == if since < 0 {
        since + 10080
    } else {
        since
    });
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
    let today = spec_place(at.day);
    let before = spec_place_before(at.day);
    assert forall|begins: int| 0 <= begins < 7 implies (#[trigger] spec_span_of_the_week(
        hours,
        begins,
        at,
    ) <==> (begins == today && spec_todays_span(hours, at)) || (begins == before
        && spec_yesterdays_span(hours, at))) by {
        lemma_a_span_of_the_week_is_todays_or_yesterdays(hours, begins, at);
    }
    assert(spec_todays_span(hours, at) ==> spec_span_of_the_week(hours, today, at));
    assert(spec_yesterdays_span(hours, at) ==> spec_span_of_the_week(hours, before, at));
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

/// QT-4, in values, for D341's "quiet from 17:00 to 09:00 on workdays and all
/// weekend", with Saturday and Sunday as whole days. With a span only on
/// Monday to Friday (`work`), Friday is quiet to before 09:00 and from 17:00
/// on, and the weekend throughout, and Monday before 09:00 is not quiet: that
/// morning belongs to the span that begins on Sunday. With a span on every day
/// (`every`), as D341 has it, it is.
pub proof fn lemma_qt4_workdays_and_a_weekend_in_values(work: QuietHours, every: QuietHours)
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
        every.on,
        every.from == 1020,
        every.to == 540,
        forall|i: int| 0 <= i < 7 ==> #[trigger] every.days@[i],
        every.whole_days == work.whole_days,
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
        spec_quiet_hours_hold(every, LocalTime { day: Weekday::Friday, minute: 1020 }),
        spec_quiet_hours_hold(every, LocalTime { day: Weekday::Sunday, minute: 1380 }),
        spec_quiet_hours_hold(every, LocalTime { day: Weekday::Monday, minute: 0 }),
        spec_quiet_hours_hold(every, LocalTime { day: Weekday::Monday, minute: 539 }),
        !spec_quiet_hours_hold(every, LocalTime { day: Weekday::Monday, minute: 540 }),
{
}

/// QT-5. What is named is what has to go first. While the account's mute is
/// named, the room's mute and the hours change nothing. Once it is off, the
/// room's mute is named if it holds, and the hours then change nothing. An
/// ended mute is as none. A local time that is not known takes away quiet
/// hours alone.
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
        spec_quiet_reason(QuietFacts { at: None, ..facts }) == if spec_quiet_reason(facts) == Some(
            Quiet::QuietHours,
        ) {
            None
        } else {
            spec_quiet_reason(facts)
        },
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
/// and quiet hours off the answer is the decision's, but for the name of "do
/// not disturb". The quiet named is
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
            &&& decided matches AnswerModel::Silent(r) ==> (!(r is Disabled) || !s.do_not_disturb
                ==> loud == QuietAnswerModel::Silent(Reason::Rule(r)))
            &&& decided == AnswerModel::Silent(Silence::Disabled) && s.do_not_disturb ==> loud
                == QuietAnswerModel::Silent(Reason::Rule(Silence::DoNotDisturb))
            &&& decided is Silent ==> answer == loud
            &&& answer == loud || (answer matches QuietAnswerModel::Silent(Reason::Quiet(_)))
            &&& answer matches QuietAnswerModel::Silent(Reason::Quiet(reason)) ==> !(
            decided is Silent) && spec_quiet_reason(quiet) == Some(reason)
        }),
{
}

/// QT-7. The total, composed with component 10's sums. Each room adds its own
/// highlights to its account's sum, and nothing while its mute holds. Each
/// account adds its sum, as the badge holds it, to the total, and nothing
/// while its setting or its timed mute holds. `counted` is what
/// [`counted_highlights`] answers, and `accounts` holds what
/// [`account_counts`](crate::notify::account_counts) does.
pub proof fn lemma_qt7_the_total_leaves_out_what_is_muted(
    rooms: Seq<RoomCount>,
    counted: Seq<u64>,
    room: nat,
    accounts: Seq<AccountCounts>,
    account: nat,
    setting: bool,
    mute: Option<Mute>,
    now: u64,
)
    requires
        counted.len() == rooms.len(),
        forall|i: int|
            0 <= i < rooms.len() ==> #[trigger] counted[i] == spec_counted(rooms[i], now),
        account < accounts.len(),
        accounts[account as int] == spec_account_counts(
            counted,
            spec_account_is_muted(setting, mute, now),
        ),
    ensures
        spec_sum(counted, 0) == 0,
        room < rooms.len() ==> spec_sum(counted, room + 1) == spec_sum(counted, room) + (
        if spec_mute_holds(rooms[room as int].mute, now) {
            0
        } else {
            rooms[room as int].highlights as int
        }),
        spec_unmuted_highlights(accounts, account + 1) == spec_unmuted_highlights(accounts, account)
            + (if setting || spec_mute_holds(mute, now) {
            0
        } else {
            spec_capped(spec_sum(counted, rooms.len())) as int
        }),
{
    lemma_nt18_the_total_is_over_every_room(Seq::empty(), counted);
    lemma_nt5_totals(accounts, account);
}

/// QT-11. However often an event is decided, that it was shown is never lost,
/// and without that the first reason stays.
pub proof fn lemma_qt11_what_was_shown_stays(first: Outcome, second: Outcome, third: Outcome)
    ensures
        ({
            let kept = spec_keep_outcome(
                Some(spec_keep_outcome(Some(spec_keep_outcome(None, first)), second)),
                third,
            );
            &&& kept is Shown <==> first is Shown || second is Shown || third is Shown
            &&& kept is Shown || kept == first
        }),
{
}

/// QT-12. The two classifications agree. Where the rule that matches a message
/// is the one that sets its room's mode, a muted room and one that lets only
/// mentions through are named alike for the message and for the room, and so is
/// a master rule that says nothing.
pub proof fn lemma_qt12_a_rule_and_the_mode_it_sets_agree(
    rule: RuleFacts,
    room: Option<RoomMode>,
    default: Option<RoomMode>,
)
    requires
        !rule.notifies,
    ensures
        ({
            let message = spec_classify_rule(Some(rule));
            let its_room = spec_classify_room(Some(false), spec_mode_set_by(rule), default);
            &&& rule.known is Master ==> message is AllOff && spec_classify_room(
                Some(true),
                room,
                default,
            ) is AllOff
            &&& spec_mode_set_by(rule) is Some && !(rule.known is Master) ==> {
                &&& message is RoomMuted <==> its_room is Nothing
                &&& message is RoomMentionsOnly <==> its_room is Mentions
                &&& message is RoomMuted || message is RoomMentionsOnly
            }
            &&& message is RoomMuted || message is RoomMentionsOnly ==> spec_mode_set_by(
                rule,
            ) is Some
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
            == Why::NeverDecided,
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
            let outlook = spec_room_outlook(push, Some(s), quiet);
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
    lemma_nt1_an_event_that_is_no_exception(ev, s, own, already);
}

/// QT-9. Push rules that let nothing through: the answer for the room is the
/// same whatever the settings and quiet are, known or not, and an event the
/// push rules do not let through is silent for them, whatever else would
/// silence it.
pub proof fn lemma_qt9_the_push_rules_come_first(
    ev: EventModel,
    s: NotifySettings,
    read: Option<NotifySettings>,
    own: Seq<u64>,
    already: Seq<Shown>,
    quiet: QuietFacts,
)
    ensures
        spec_room_outlook(RoomPush::Nothing, read, quiet) == Outlook::Off(RoomPush::Nothing),
        spec_room_outlook(RoomPush::AllOff, read, quiet) == Outlook::Off(RoomPush::AllOff),
        !ev.push_notify ==> spec_decide_with_quiet(ev, s, own, already, quiet)
            == QuietAnswerModel::Silent(Reason::Rule(Silence::PushRules)),
{
    lemma_nt1_shown_only_when_allowed(ev, s, own, already);
}

/// QT-9. Push rules that are not known hide no silence: what silences a room
/// whose push rules let everything through is the answer for it with unknown
/// ones too, and where nothing does the answer is that it is not known.
/// Settings that are not known leave it unknown under any of these push rules,
/// also while a mute holds.
pub proof fn lemma_qt9_unknown_push_rules_hide_no_silence(s: NotifySettings, quiet: QuietFacts)
    ensures
        ({
            let every = spec_room_outlook(RoomPush::Every, Some(s), quiet);
            let mentions = spec_room_outlook(RoomPush::Mentions, Some(s), quiet);
            let unknown = spec_room_outlook(RoomPush::Unknown, Some(s), quiet);
            &&& every is Silent || (every is Every && mentions is Mentions && unknown is Unknown)
            &&& every is Silent ==> unknown == every && mentions == every
            &&& spec_room_outlook(RoomPush::Every, None, quiet) is Unknown
            &&& spec_room_outlook(RoomPush::Mentions, None, quiet) is Unknown
            &&& spec_room_outlook(RoomPush::Unknown, None, quiet) is Unknown
        }),
{
}

} // verus!
