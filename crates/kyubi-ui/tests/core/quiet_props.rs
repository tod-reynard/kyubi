// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Quiet and its reasons (component 101, QT-1 to QT-9, QT-11 and QT-12),
//! from the sentences of
//! [D340, D341 and D342](../../../../docs/architecture.md#decision-records)
//! and of the functions' own documentation, in other forms than theirs: a
//! week painted minute by minute, sorted lists and tables of reasons. The
//! specification functions of `kyubi_core::quiet` were not read. What rule
//! sets on a homeserver come to is `push_rule_reasons` in `kyubi-matrix`.

use std::iter::successors;

use kyubi_core::layout::AcctRef;
use kyubi_core::notify::{
    ContentLevel, EventFacts, Notification, NotifyAnswer, NotifySettings, SharedEvent, Shown,
    Silence, ThreadReply, account_counts, decide_notification,
};
use kyubi_core::quiet::{
    KnownRule, Length, LocalTime, MessageFacts, Mute, Outcome, Outlook, PushRule, Quiet,
    QuietAnswer, QuietFacts, QuietHours, Reason, RoomCount, RoomMode, RoomPush, RuleFacts,
    RuleKind, Weekday, Why, classify_room, classify_rule, counted_highlights, decide_with_quiet,
    keep_outcome, mute_for, mute_holds, next_end, quiet_hours_hold, quiet_reason, room_outlook,
    why_message,
};
use kyubi_core::thread_rules::{Subscription, ThreadNotify};
use proptest::prelude::*;

const DAY: usize = 1_440;
const WEEK: usize = 7 * DAY;
/// The time the tests about events are at, by the wall clock.
const NOW: u64 = 1_800_000_000_000;

const BOTH: [bool; 2] = [false, true];

/// The days in the order of the lists of days. The `match` has no wildcard,
/// here and below, so that a new variant has to be given its place.
fn weekdays() -> Vec<Weekday> {
    use Weekday as D;
    successors(Some(D::Monday), |day| match day {
        D::Monday => Some(D::Tuesday),
        D::Tuesday => Some(D::Wednesday),
        D::Wednesday => Some(D::Thursday),
        D::Thursday => Some(D::Friday),
        D::Friday => Some(D::Saturday),
        D::Saturday => Some(D::Sunday),
        D::Sunday => None,
    })
    .collect()
}

/// Every reason the notification decision has.
fn silences() -> Vec<Silence> {
    use Silence as S;
    successors(Some(S::PushRules), |silence| match silence {
        S::PushRules => Some(S::Thread),
        S::Thread => Some(S::Disabled),
        S::Disabled => Some(S::DoNotDisturb),
        S::DoNotDisturb => Some(S::OwnAccount),
        S::OwnAccount => Some(S::AlreadyNamed),
        S::AlreadyNamed => None,
    })
    .collect()
}

/// Every kind of quiet, a mute with an end and without one.
fn quiets() -> Vec<Quiet> {
    use Quiet as Q;
    let end = Mute::Until(NOW);
    successors(Some(Q::RoomMuted(Mute::Always)), |quiet| match quiet {
        Q::RoomMuted(Mute::Always) => Some(Q::RoomMuted(end)),
        Q::RoomMuted(Mute::Until(_)) => Some(Q::AccountMuted(Mute::Always)),
        Q::AccountMuted(Mute::Always) => Some(Q::AccountMuted(end)),
        Q::AccountMuted(Mute::Until(_)) => Some(Q::QuietHours),
        Q::QuietHours => None,
    })
    .collect()
}

/// Every outcome of an event.
fn outcomes() -> Vec<Outcome> {
    let rules = silences().into_iter().map(Reason::Rule);
    let reasons = rules.chain(quiets().into_iter().map(Reason::Quiet));
    let silent = reasons.map(Outcome::Silent);
    std::iter::once(Outcome::Shown).chain(silent).collect()
}

/// Every meaning of a push rule.
fn push_rules() -> Vec<PushRule> {
    use PushRule as P;
    successors(Some(P::Unknown), |rule| match rule {
        P::Unknown => Some(P::Notifies),
        P::Notifies => Some(P::NoRule),
        P::NoRule => Some(P::AllOff),
        P::AllOff => Some(P::RoomMuted),
        P::RoomMuted => Some(P::RoomMentionsOnly),
        P::RoomMentionsOnly => Some(P::SenderMuted),
        P::SenderMuted => Some(P::Notice),
        P::Notice => Some(P::Edit),
        P::Edit => Some(P::Reaction),
        P::Reaction => Some(P::Membership),
        P::Membership => Some(P::Other),
        P::Other => None,
    })
    .collect()
}

/// Every kind of a push rule.
fn rule_kinds() -> Vec<RuleKind> {
    use RuleKind as K;
    successors(Some(K::Override), |kind| match kind {
        K::Override => Some(K::Content),
        K::Content => Some(K::PostContent),
        K::PostContent => Some(K::Room),
        K::Room => Some(K::Sender),
        K::Sender => Some(K::Underride),
        K::Underride => None,
    })
    .collect()
}

/// Every push rule that has a reason of its own, and any other.
fn known_rules() -> Vec<KnownRule> {
    use KnownRule as K;
    successors(Some(K::Master), |known| match known {
        K::Master => Some(K::Notice),
        K::Notice => Some(K::Edit),
        K::Edit => Some(K::Reaction),
        K::Reaction => Some(K::Membership),
        K::Membership => Some(K::Other),
        K::Other => None,
    })
    .collect()
}

/// No mode, and every mode.
fn modes() -> Vec<Option<RoomMode>> {
    use RoomMode as M;
    let every = successors(Some(M::Every), |mode| match mode {
        M::Every => Some(M::Mentions),
        M::Mentions => Some(M::Nothing),
        M::Nothing => None,
    });
    std::iter::once(None).chain(every.map(Some)).collect()
}

/// Everything the push rules can let through of a room.
fn pushes() -> Vec<RoomPush> {
    use RoomPush as P;
    successors(Some(P::Unknown), |push| match push {
        P::Unknown => Some(P::Every),
        P::Every => Some(P::Mentions),
        P::Mentions => Some(P::Nothing),
        P::Nothing => Some(P::AllOff),
        P::AllOff => None,
    })
    .collect()
}

/// Every content level.
fn levels() -> Vec<ContentLevel> {
    use ContentLevel as C;
    successors(Some(C::Generic), |level| match level {
        C::Generic => Some(C::Sender),
        C::Sender => Some(C::Full),
        C::Full => None,
    })
    .collect()
}

/// Every combination of the notification settings.
fn all_settings() -> Vec<NotifySettings> {
    let mut all = Vec::new();
    for content in levels() {
        for bits in 0..1_u8 << 7 {
            let on = |bit: u8| bits >> bit & 1 == 1;
            all.push(NotifySettings {
                enabled: on(0),
                content,
                images: on(1),
                show_account: on(2),
                from_own_accounts: on(3),
                encrypted_text: on(4),
                show_room: on(5),
                do_not_disturb: on(6),
            });
        }
    }
    all
}

/// No quiet hours.
const OFF: QuietHours = QuietHours {
    on: false,
    from: 22 * 60,
    to: 7 * 60,
    days: [true; 7],
    whole_days: [true; 7],
};

/// Quiet hours over every night, on.
const NIGHTS: QuietHours = QuietHours {
    on: true,
    whole_days: [false; 7],
    ..OFF
};

const AT_NIGHT: LocalTime = LocalTime {
    day: Weekday::Wednesday,
    minute: 23 * 60,
};
const AT_NOON: LocalTime = LocalTime {
    day: Weekday::Wednesday,
    minute: 12 * 60,
};

/// The quiet hours and local times the tests about events use, and whether
/// they are quiet. The hours themselves are tested against a painted week.
const HOURS: [(QuietHours, Option<LocalTime>, bool); 5] = [
    (OFF, Some(AT_NIGHT), false),
    (NIGHTS, Some(AT_NIGHT), true),
    (NIGHTS, Some(AT_NOON), false),
    (NIGHTS, None, false),
    (OFF, None, false),
];

/// No mute, one that has ended, one that ends right now, one that ends in a
/// moment and one without an end; and whether each holds at [`NOW`].
const MUTES: [(Option<Mute>, bool); 5] = [
    (None, false),
    (Some(Mute::Until(1)), false),
    (Some(Mute::Until(NOW)), false),
    (Some(Mute::Until(NOW + 1)), true),
    (Some(Mute::Always), true),
];

/// Every combination of [`HOURS`] and two [`MUTES`], each with the quiet
/// that is named: the first of the account's mute, the room's and quiet
/// hours.
fn quiet_cases() -> Vec<(QuietFacts, Option<Quiet>)> {
    let mut cases = Vec::new();
    for (room, room_holds) in MUTES {
        for (account, account_holds) in MUTES {
            for (hours, at, hours_hold) in HOURS {
                let table = [
                    account.filter(|_| account_holds).map(Quiet::AccountMuted),
                    room.filter(|_| room_holds).map(Quiet::RoomMuted),
                    hours_hold.then_some(Quiet::QuietHours),
                ];
                let facts = QuietFacts {
                    room,
                    account,
                    hours,
                    now: NOW,
                    at,
                };
                cases.push((facts, table.into_iter().flatten().next()));
            }
        }
    }
    cases
}

/// A week of 10,080 minutes from Monday's midnight, each quiet or not,
/// painted day by day: a whole day over the day, and a span from the minute
/// it starts on for as long as it is, over the week's end into its start.
fn painted(hours: &QuietHours) -> Vec<bool> {
    let mut week = vec![false; WEEK];
    if !hours.on {
        return week;
    }
    let (from, to) = (usize::from(hours.from), usize::from(hours.to));
    let length = (to + DAY - from) % DAY;
    for day in 0..7 {
        let midnight = day * DAY;
        if hours.whole_days[day] {
            week[midnight..midnight + DAY].fill(true);
        }
        if hours.days[day] {
            for minute in 0..length {
                week[(midnight + from + minute) % WEEK] = true;
            }
        }
    }
    week
}

/// The minutes of the week at which the core says that it is quiet.
fn answered(hours: &QuietHours) -> Vec<bool> {
    weekdays()
        .into_iter()
        .flat_map(|day| (0..1_440).map(move |minute| LocalTime { day, minute }))
        .map(|at| quiet_hours_hold(hours, at))
        .collect()
}

/// Where a week differs from the painted one, as day and minute.
fn compare(hours: &QuietHours) -> Result<(), String> {
    let (wanted, got) = (painted(hours), answered(hours));
    assert_eq!(got.len(), WEEK);
    match (0..WEEK).find(|at| wanted[*at] != got[*at]) {
        None => Ok(()),
        Some(at) => Err(format!(
            "day {} at {}: {} for {hours:?}",
            at / DAY,
            at % DAY,
            got[at]
        )),
    }
}

/// Seven days from the bits of a number, Monday the lowest.
fn days(bits: u8) -> [bool; 7] {
    std::array::from_fn(|day| bits >> day & 1 == 1)
}

/// An event that another person sent in the account's room.
fn event<'a>(thread: Option<ThreadReply>) -> EventFacts<'a> {
    EventFacts {
        account: AcctRef::new(2),
        room: 7,
        event: SharedEvent { room: 70, id: 700 },
        sender: 9,
        encrypted: true,
        push_notify: true,
        push_highlight: false,
        thread,
        sender_name: "Carol",
        body: "hello",
        room_name: "Garden",
    }
}

/// The record of a notification shown for [`event`] that names `account`.
fn shown(account: u32) -> Shown {
    Shown {
        event: SharedEvent { room: 70, id: 700 },
        account: AcctRef::new(account),
        room: 7,
        content: ContentLevel::Full,
        images: true,
        show_account: true,
        encrypted_text: true,
        show_room: true,
    }
}

/// Everything a notification holds. The pattern names each field, so that a
/// new one has to be compared too.
fn parts(n: &Notification<'_>) -> impl PartialEq + std::fmt::Debug {
    let Notification {
        accounts,
        sender,
        text,
        room,
        image,
        opens,
        record,
    } = n;
    let texts = (sender.map(str::to_owned), (*text).to_owned());
    let room = room.map(str::to_owned);
    (accounts.clone(), texts, room, *image, *opens, *record)
}

/// D341: every set of days with spans within a day, over midnight, of equal
/// times and at the day's edges, without and with one whole day; and the same
/// hours turned off.
#[test]
fn quiet_hours_are_the_week_painted_span_by_span() {
    let times = [
        (17 * 60, 9 * 60),
        (9 * 60, 17 * 60),
        (0, 1_439),
        (1_439, 0),
        (0, 0),
        (600, 600),
        (600, 599),
        (600, 601),
        (1, 0),
        (0, 1),
    ];
    for (from, to) in times {
        for spans in 0..1 << 7 {
            for whole in [0, 1 << (spans % 7)] {
                let hours = QuietHours {
                    on: true,
                    from,
                    to,
                    days: days(spans),
                    whole_days: days(whole),
                };
                assert_eq!(compare(&hours), Ok(()));
            }
        }
        let off = QuietHours {
            on: false,
            from,
            to,
            days: [true; 7],
            whole_days: [true; 7],
        };
        assert_eq!(compare(&off), Ok(()));
        assert!(!answered(&off).contains(&true), "off");
    }
}

/// D341's own example. From 17:00 to 09:00 on workdays and all weekend is a
/// span on every day with both whole days; with spans on Monday to Friday
/// alone, Monday before 09:00 is not quiet, and Saturday's morning is.
#[test]
fn the_example_of_the_record_is_quiet_as_it_says() {
    let hours = |spans: [bool; 7]| QuietHours {
        on: true,
        from: 17 * 60,
        to: 9 * 60,
        days: spans,
        whole_days: [false, false, false, false, false, true, true],
    };
    let every_day = hours([true; 7]);
    let workdays = hours([true, true, true, true, true, false, false]);
    for (at, day) in weekdays().into_iter().enumerate() {
        for minute in 0..1_440 {
            let at_work = (9 * 60..17 * 60).contains(&minute) && at < 5;
            let time = LocalTime { day, minute };
            assert_eq!(quiet_hours_hold(&every_day, time), !at_work, "{time:?}");
            let monday_morning = at == 0 && minute < 9 * 60;
            assert_eq!(
                quiet_hours_hold(&workdays, time),
                !at_work && !monday_morning,
                "{time:?}"
            );
        }
    }
    let nights = QuietHours {
        whole_days: [false; 7],
        ..workdays
    };
    let saturday = |minute| LocalTime {
        day: Weekday::Saturday,
        minute,
    };
    assert!(quiet_hours_hold(&nights, saturday(539)), "Friday's span");
    assert!(!quiet_hours_hold(&nights, saturday(540)), "it is over");
    assert!(!quiet_hours_hold(&nights, saturday(1_020)), "none begins");
}

/// Times that are no minute of a day are answered too.
#[test]
fn quiet_hours_have_an_answer_for_any_numbers() {
    let numbers = [0, 1, 1_439, 1_440, 2_880, u16::MAX - 1, u16::MAX];
    for from in numbers {
        for to in numbers {
            for minute in numbers {
                for day in weekdays() {
                    let hours = QuietHours { from, to, ..NIGHTS };
                    let _either = quiet_hours_hold(&hours, LocalTime { day, minute });
                }
            }
        }
    }
}

/// D340: a mute with an end holds up to it, and from it on no more; one
/// without an end holds until it is taken off, and none does not hold.
#[test]
fn a_mute_holds_until_its_end() {
    let times = [0, 1, 2, NOW - 1, NOW, NOW + 1, u64::MAX - 1, u64::MAX];
    for now in times {
        assert!(!mute_holds(None, now));
        assert!(mute_holds(Some(Mute::Always), now));
        for end in times {
            let over = (end..=u64::MAX).contains(&now);
            assert_eq!(
                mute_holds(Some(Mute::Until(end)), now),
                !over,
                "{end} at {now}"
            );
        }
    }
}

/// D340's lengths: minutes from now, counted here in 128 bits, a time, and
/// for good. A length that is over at once starts nothing.
#[test]
fn a_mute_ends_its_length_after_it_starts() {
    let numbers = [0, 1, 59, 60, 480, u64::MAX / 60_000, u64::MAX / 60_000 + 1];
    let numbers = numbers.into_iter().chain([u64::MAX - 1, u64::MAX]);
    let times = [0, 1, NOW, u64::MAX - 60_001, u64::MAX - 60_000];
    let times = times
        .into_iter()
        .chain([u64::MAX - 59_999, u64::MAX - 1, u64::MAX]);
    for now in times.clone() {
        assert_eq!(mute_for(Length::Always, now), Some(Mute::Always));
        for minutes in numbers.clone() {
            let exact = u128::from(now) + u128::from(minutes) * 60 * 1_000;
            let end = u64::try_from(exact).unwrap_or(u64::MAX);
            let mute = mute_for(Length::Minutes(minutes), now);
            let wanted = (end != now).then_some(Mute::Until(end));
            assert_eq!(mute, wanted, "{minutes} minutes from {now}");
        }
        for at in times.clone().chain([now.saturating_sub(1)]) {
            let past = (0..=now).contains(&at);
            let wanted = (!past).then_some(Mute::Until(at));
            assert_eq!(mute_for(Length::At(at), now), wanted, "{at} from {now}");
        }
    }
}

/// D342: each run of up to three decisions about one event. "Once it was
/// shown, that is the answer that stays, and otherwise the first one is."
#[test]
fn the_first_outcome_is_kept_unless_the_event_was_shown() {
    let all = outcomes();
    let keep = |run: &[Outcome]| {
        run.iter()
            .fold(None, |kept, new| Some(keep_outcome(kept, *new)))
    };
    let wanted = |run: &[Outcome]| {
        if run.contains(&Outcome::Shown) {
            Some(Outcome::Shown)
        } else {
            run.first().copied()
        }
    };
    for first in &all {
        for second in &all {
            for third in &all {
                let run = [*first, *second, *third];
                for length in 1..=3 {
                    let run = &run[..length];
                    assert_eq!(keep(run), wanted(run), "{run:?}");
                }
            }
        }
    }
}

/// The first line that applies of the account's mute, the room's and quiet
/// hours, which "do not hold" where the local time is not known (D341).
#[test]
fn the_quiet_named_is_the_first_that_holds() {
    for (facts, wanted) in quiet_cases() {
        assert_eq!(quiet_reason(&facts), wanted, "{facts:?}");
    }
}

/// Which thread replies the tests ask about, and whether the thread rules
/// let them through when they are no mentions.
const THREADS: [(Option<ThreadReply>, bool); 3] = [
    (None, true),
    (
        Some(ThreadReply {
            mode: ThreadNotify::All,
            subscription: Subscription::Unavailable,
        }),
        true,
    ),
    (
        Some(ThreadReply {
            mode: ThreadNotify::Mentions,
            subscription: Subscription::Subscribed,
        }),
        false,
    ),
];

/// Every setting, quiet, thread case, own or other sender, and an event that
/// is new, shown for another account or named already. The reason is the
/// first line that holds of a table: the notification decision's own, with
/// "do not disturb" named as itself whenever it is on, then quiet (D342).
/// What is shown is what the notification decision shows, field by field.
#[test]
fn an_event_is_silent_for_the_first_reason_in_the_table() {
    let settings = all_settings();
    let cases = quiet_cases();
    let own = [3, 9];
    for (i, s) in settings.iter().enumerate() {
        for (j, (quiet, holds)) in cases.iter().enumerate() {
            for (thread, thread_allows) in THREADS {
                for push_notify in BOTH {
                    let ev = EventFacts {
                        push_notify,
                        ..event(thread)
                    };
                    // Every pair of sender and records comes up for each
                    // setting and for each quiet.
                    let own = if (i + j) % 2 == 0 {
                        &own[..]
                    } else {
                        &own[..1]
                    };
                    let records: &[u32] = [&[][..], &[1], &[1, 2]][(i / 2 + j) % 3];
                    let already: Vec<Shown> = records.iter().map(|a| shown(*a)).collect();
                    let table = [
                        (!push_notify, Silence::PushRules),
                        (!thread_allows, Silence::Thread),
                        (s.do_not_disturb, Silence::DoNotDisturb),
                        (!s.enabled, Silence::Disabled),
                        (
                            own.contains(&ev.sender) && !s.from_own_accounts,
                            Silence::OwnAccount,
                        ),
                        (records.contains(&2), Silence::AlreadyNamed),
                    ];
                    let wanted = table
                        .iter()
                        .find(|(applies, _)| *applies)
                        .map(|(_, silence)| Reason::Rule(*silence))
                        .or(holds.map(Reason::Quiet));
                    let context = || format!("{s:?} {quiet:?} {thread:?} {records:?}");
                    let plain = decide_notification(&ev, *s, own, &already);
                    let answer = decide_with_quiet(&ev, *s, own, &already, quiet);
                    match (answer, plain) {
                        (QuietAnswer::Silent(reason), plain) => {
                            assert_eq!(Some(reason), wanted, "{}", context());
                            let quieted = matches!(reason, Reason::Quiet(_));
                            let silent = matches!(plain, NotifyAnswer::Silent(_));
                            assert_eq!(silent, !quieted, "{}", context());
                        }
                        (QuietAnswer::Show(got), NotifyAnswer::Show(plain))
                        | (QuietAnswer::Merge(got), NotifyAnswer::Merge(plain)) => {
                            assert_eq!(wanted, None, "{}", context());
                            assert_eq!(parts(&got), parts(&plain), "{}", context());
                        }
                        (got, plain) => {
                            unreachable!("{got:?}, not {plain:?}: {}", context())
                        }
                    }
                }
            }
        }
    }
}

/// D340: "nothing of the room, or of any room of the account, posts a
/// desktop notification, a mention included", and quiet hours do the same.
#[test]
fn a_mention_is_no_exception_from_quiet() {
    let ev = EventFacts {
        push_highlight: true,
        ..event(None)
    };
    let s = loud();
    for (quiet, holds) in quiet_cases() {
        match decide_with_quiet(&ev, s, &[], &[], &quiet) {
            QuietAnswer::Silent(reason) => {
                assert_eq!(Some(reason), holds.map(Reason::Quiet), "{quiet:?}");
            }
            QuietAnswer::Show(_) => assert_eq!(holds, None, "{quiet:?}"),
            QuietAnswer::Merge(_) => unreachable!("nothing was shown before"),
        }
    }
}

/// Settings under which everything is shown.
fn loud() -> NotifySettings {
    NotifySettings {
        enabled: true,
        content: ContentLevel::Full,
        images: true,
        show_account: true,
        from_own_accounts: true,
        encrypted_text: true,
        show_room: true,
        do_not_disturb: false,
    }
}

/// D342: the session's "do not disturb" turns `notifications.messages.enabled` off
/// for the window, which passes both. It is named as itself for a message
/// and for a room, also while a mute holds; the setting alone is named as
/// the setting.
#[test]
fn do_not_disturb_is_named_as_itself() {
    let named = |do_not_disturb| {
        let s = NotifySettings {
            enabled: false,
            do_not_disturb,
            ..loud()
        };
        for (quiet, _) in quiet_cases() {
            let wanted = Reason::Rule(if do_not_disturb {
                Silence::DoNotDisturb
            } else {
                Silence::Disabled
            });
            match decide_with_quiet(&event(None), s, &[], &[], &quiet) {
                QuietAnswer::Silent(reason) => assert_eq!(reason, wanted, "{quiet:?}"),
                shown => unreachable!("{shown:?} for {quiet:?}"),
            }
            assert_eq!(
                room_outlook(RoomPush::Every, Some(s), &quiet),
                Outlook::Silent(wanted),
                "{quiet:?}"
            );
        }
    };
    named(true);
    named(false);
}

/// The answer for a room for every state of its push rules, setting and
/// quiet. Rules that let nothing through come first, then settings that are
/// not known. Else "the answer for a room agrees with the decision for a
/// message in it" (D342): a plain message that the rules let through is
/// decided, and the room's answer is that one's reason, or where it is shown
/// what the push rules let through.
#[test]
fn a_rooms_answer_is_the_decision_for_a_message_in_it() {
    let cases = quiet_cases();
    for push in pushes() {
        let off = match push {
            RoomPush::Nothing | RoomPush::AllOff => true,
            RoomPush::Unknown | RoomPush::Every | RoomPush::Mentions => false,
        };
        for (quiet, _) in &cases {
            let wanted = if off {
                Outlook::Off(push)
            } else {
                Outlook::Unknown
            };
            assert_eq!(room_outlook(push, None, quiet), wanted, "{quiet:?}");
            for s in all_settings() {
                let ev = EventFacts {
                    push_highlight: push == RoomPush::Mentions,
                    ..event(None)
                };
                let wanted = match (push, decide_with_quiet(&ev, s, &[], &[], quiet)) {
                    (RoomPush::Nothing | RoomPush::AllOff, _) => Outlook::Off(push),
                    (_, QuietAnswer::Silent(reason)) => Outlook::Silent(reason),
                    (RoomPush::Every, _) => Outlook::Every,
                    (RoomPush::Mentions, _) => Outlook::Mentions,
                    (RoomPush::Unknown, _) => Outlook::Unknown,
                };
                let got = room_outlook(push, Some(s), quiet);
                assert_eq!(got, wanted, "{push:?} {s:?} {quiet:?}");
            }
        }
    }
}

/// D342: "What was decided counts, not what would be", whatever else is
/// known. For the rest the account's own message is its own, and the push
/// rule is the reason where it says nothing; one that would notify says only
/// that kyubi did not decide, and one that is not known says nothing.
#[test]
fn what_was_decided_is_why_and_else_the_push_rule() {
    for rule in push_rules() {
        let by_rule = match rule {
            PushRule::Unknown => Why::Unknown,
            PushRule::Notifies => Why::NeverDecided,
            PushRule::NoRule
            | PushRule::AllOff
            | PushRule::RoomMuted
            | PushRule::RoomMentionsOnly
            | PushRule::SenderMuted
            | PushRule::Notice
            | PushRule::Edit
            | PushRule::Reaction
            | PushRule::Membership
            | PushRule::Other => Why::Rule(rule),
        };
        for own in BOTH {
            let why = |decided| why_message(&MessageFacts { own, decided, rule });
            assert_eq!(why(None), if own { Why::Own } else { by_rule }, "{rule:?}");
            for outcome in outcomes() {
                let wanted = match outcome {
                    Outcome::Shown => Why::Notified,
                    Outcome::Silent(reason) => Why::Silent(reason),
                };
                assert_eq!(why(Some(outcome)), wanted, "own {own}, {rule:?}");
            }
        }
    }
}

/// The meaning of a rule that says nothing, by where rules of that sort can
/// be: the predefined ones are overrides; an override for the room mutes it,
/// and a rule of the room's own kind comes after the ones for mentions.
/// `None` for facts that no rule set gives, or that the design does not name.
fn silent_meaning(rule: RuleFacts) -> Option<PushRule> {
    match (rule.kind, rule.known, rule.names_the_room) {
        (RuleKind::Override, KnownRule::Master, false) => Some(PushRule::AllOff),
        (RuleKind::Override, KnownRule::Notice, false) => Some(PushRule::Notice),
        (RuleKind::Override, KnownRule::Edit, false) => Some(PushRule::Edit),
        (RuleKind::Override, KnownRule::Reaction, false) => Some(PushRule::Reaction),
        (RuleKind::Override, KnownRule::Membership, false) => Some(PushRule::Membership),
        (RuleKind::Override, KnownRule::Other, true) => Some(PushRule::RoomMuted),
        (RuleKind::Room, KnownRule::Other, true) => Some(PushRule::RoomMentionsOnly),
        (RuleKind::Sender, KnownRule::Other, false) => Some(PushRule::SenderMuted),
        (
            RuleKind::Override | RuleKind::Content | RuleKind::PostContent | RuleKind::Underride,
            KnownRule::Other,
            false,
        ) => Some(PushRule::Other),
        (_, _, true)
        | (RuleKind::Room, _, false)
        | (
            RuleKind::Content | RuleKind::PostContent | RuleKind::Sender | RuleKind::Underride,
            KnownRule::Master
            | KnownRule::Notice
            | KnownRule::Edit
            | KnownRule::Reaction
            | KnownRule::Membership,
            false,
        ) => None,
    }
}

/// Every rule the core can be told of. One that notifies does so "whichever
/// it is", none is "no rule", and a rule is never said to be unknown.
#[test]
fn a_push_rule_means_what_its_place_says() {
    assert_eq!(classify_rule(None), PushRule::NoRule);
    for kind in rule_kinds() {
        for known in known_rules() {
            for names_the_room in BOTH {
                let facts = |notifies| RuleFacts {
                    kind,
                    known,
                    names_the_room,
                    notifies,
                };
                assert_eq!(classify_rule(Some(facts(true))), PushRule::Notifies);
                let silent = facts(false);
                let meaning = classify_rule(Some(silent));
                if let Some(wanted) = silent_meaning(silent) {
                    assert_eq!(meaning, wanted, "{silent:?}");
                }
                assert!(
                    ![PushRule::Unknown, PushRule::Notifies, PushRule::NoRule].contains(&meaning),
                    "{meaning:?} for {silent:?}"
                );
            }
        }
    }
}

/// Every input: the first that is there of the master rule, the room's own
/// mode and the default, where nothing before it is unknown.
#[test]
fn a_rooms_push_rules_are_read_from_the_master_rule_down() {
    let by_mode = |mode| match mode {
        None => RoomPush::Unknown,
        Some(RoomMode::Every) => RoomPush::Every,
        Some(RoomMode::Mentions) => RoomPush::Mentions,
        Some(RoomMode::Nothing) => RoomPush::Nothing,
    };
    for room in modes() {
        for default in modes() {
            let of = |all_off| classify_room(all_off, room, default);
            assert_eq!(of(None), RoomPush::Unknown, "{room:?} {default:?}");
            assert_eq!(of(Some(true)), RoomPush::AllOff, "{room:?} {default:?}");
            let line = [room, default].into_iter().flatten().next();
            assert_eq!(of(Some(false)), by_mode(line), "{room:?} {default:?}");
        }
    }
}

/// Few distinct ends around few distinct times, so that many are equal, and
/// the largest.
fn time() -> impl Strategy<Value = u64> {
    prop_oneof![4 => 0_u64..12, 1 => (u64::MAX - 2)..=u64::MAX]
}

fn mute() -> impl Strategy<Value = Mute> {
    prop_oneof![4 => time().prop_map(Mute::Until), 1 => Just(Mute::Always)]
}

/// Times of day, the round ones and midnight's neighbours more often.
fn minute() -> impl Strategy<Value = u16> {
    prop_oneof![
        3 => 0_u16..1_440,
        1 => proptest::sample::select(vec![0_u16, 1, 540, 1_020, 1_438, 1_439]),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2_000, .. ProptestConfig::default() })]

    /// The next end is the first in a sorted list of those still to come:
    /// no mute starts or stops before it, and at it one stops.
    #[test]
    fn the_next_end_is_the_first_to_come(
        mutes in proptest::collection::vec(mute(), 0..8),
        now in time(),
    ) {
        let mut ends: Vec<u64> = mutes
            .iter()
            .filter_map(|mute| match mute {
                Mute::Until(end) => Some(*end),
                Mute::Always => None,
            })
            .collect();
        ends.sort_unstable();
        let next = next_end(&mutes, now);
        prop_assert_eq!(next, ends.into_iter().find(|end| *end > now));
        let holding = |at| -> Vec<bool> { mutes.iter().map(|m| mute_holds(Some(*m), at)).collect() };
        if let Some(next) = next {
            prop_assert_eq!(holding(next - 1), holding(now));
            prop_assert_ne!(holding(next), holding(now));
        } else {
            prop_assert_eq!(holding(u64::MAX), holding(now));
        }
    }

    /// D340: a muted room's highlights "are left out of the total", and
    /// every other room's stay. The account's own mute leaves all out.
    #[test]
    fn a_muted_rooms_highlights_are_left_out(
        rooms in proptest::collection::vec(
            (0_u64..5, proptest::option::of(mute()))
                .prop_map(|(highlights, mute)| RoomCount { highlights, mute }),
            0..8,
        ),
        now in time(),
        account in proptest::option::of(mute()),
    ) {
        let counted = counted_highlights(&rooms, now);
        prop_assert_eq!(counted.len(), rooms.len());
        let mut total = 0;
        for (room, counted) in rooms.iter().zip(&counted) {
            let muted = match room.mute {
                None => false,
                Some(Mute::Always) => true,
                Some(Mute::Until(end)) => !(0..=now).contains(&end),
            };
            prop_assert_eq!(*counted, if muted { 0 } else { room.highlights });
            total += counted;
        }
        let muted = mute_holds(account, now);
        let badge = kyubi_core::notify::badge_total(&[account_counts(&counted, muted)]);
        prop_assert_eq!(badge, if muted { 0 } else { total });
    }
}

proptest! {
    // Each case is a whole week.
    #![proptest_config(ProptestConfig { cases: 300, .. ProptestConfig::default() })]

    /// Any span and any days, against the painted week.
    #[test]
    fn any_quiet_hours_are_the_painted_week(
        (from, to) in (minute(), minute()),
        (spans, whole) in (0_u8..128, 0_u8..128),
        on in proptest::bool::weighted(0.9),
    ) {
        let hours = QuietHours { on, from, to, days: days(spans), whole_days: days(whole) };
        prop_assert_eq!(compare(&hours), Ok(()));
    }
}
