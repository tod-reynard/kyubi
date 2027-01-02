// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::notify` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! scenario tables written from the prose of accounts-and-crypto.md's
//! "Notifications and unread counts" and privacy-and-security.md's "OS
//! notifications", independently of the specs: muted accounts, own-account
//! senders, a shared event seen by two accounts, encrypted rooms under
//! each content level, thread replies and the badge total. NT-1 to NT-9.
//! What the notification path decides around the decision (NT-10 to
//! NT-15) is checked over every case: which events are reported, an
//! unknown encryption state, the settings as read, where the thread rules
//! apply and the posted text. So are the rules added for the owner's
//! decisions of 2026-12-06 and the M6 shell work (NT-16 to NT-20): nothing
//! older than the session's start, a timed "do not disturb", an account's
//! count from its rooms, the process's delivery and the mute as read. The
//! two settings of the owner's answer to Q136 (NT-21 to NT-24) have the
//! tests D77 asks for, written by neither Verus role, apart from the cases
//! that rest on a reading of Q265.

use kyubi_core::layout::AcctRef;
use kyubi_core::notify::{
    AccountCounts, AccountNames, ContentLevel, Delivery, DoNotDisturb, EventFacts, FlaggedAs,
    ListState, Named, Notification, NotifyAnswer, NotifyReads, NotifySession, NotifySettings,
    Passed, Read, RoomEncryption, SharedEvent, Shown, Silence, ThreadReply, TitleReader,
    account_counts, badge_total, body_as_markup, counts_as_encrypted, decide_notification,
    delivery_for, delivery_of, dnd_holds, posted_text, settings_as_read, thread_rules_apply,
};
use kyubi_core::thread_rules::{Subscription, ThreadNotify};
use proptest::prelude::*;

const BOOLS: [bool; 2] = [false, true];
const LEVELS: [ContentLevel; 3] = [
    ContentLevel::Generic,
    ContentLevel::Sender,
    ContentLevel::Full,
];
const SENDER: &str = "a sender's name";
const BODY: &str = "the message text";
/// The users of the profile's local accounts, as interned identities.
const OWN: [u64; 2] = [900, 901];

/// An event account 1 received in its room 10, from a user who is no local
/// account, which the push rules notify for.
fn event() -> EventFacts<'static> {
    EventFacts {
        account: AcctRef::new(1),
        room: 10,
        event: SharedEvent { room: 40, id: 7 },
        sender: 500,
        encrypted: false,
        push_notify: true,
        push_highlight: false,
        thread: None,
        sender_name: SENDER,
        body: BODY,
        room_name: "",
    }
}

/// The defaults of configuration.md: enabled, `generic`, no images, the
/// account label shown, nothing from own accounts, and of the two settings
/// of 2026-12-12 (NT-23): the text of an encrypted room shown, the room not
/// named.
fn defaults() -> NotifySettings {
    NotifySettings {
        enabled: true,
        content: ContentLevel::Generic,
        images: false,
        show_account: true,
        from_own_accounts: false,
        encrypted_text: true,
        show_room: false,
        do_not_disturb: false,
    }
}

#[expect(
    clippy::panic,
    reason = "a test helper that fails the test with the answer it got"
)]
fn shown(answer: NotifyAnswer<'_>) -> Notification<'_> {
    match answer {
        NotifyAnswer::Show(notification) => notification,
        other => panic!("expected a new notification, got {other:?}"),
    }
}

#[expect(
    clippy::panic,
    reason = "a test helper that fails the test with the answer it got"
)]
fn merged(answer: NotifyAnswer<'_>) -> Notification<'_> {
    match answer {
        NotifyAnswer::Merge(notification) => notification,
        other => panic!("expected a merged notification, got {other:?}"),
    }
}

#[test]
fn nt1_nt3_shown_only_when_every_switch_allows_it() {
    let mut shown_count = 0_u32;
    for push_notify in BOOLS {
        for enabled in BOOLS {
            for do_not_disturb in BOOLS {
                for from_own_accounts in BOOLS {
                    for sender in [500, 901] {
                        let ev = EventFacts {
                            push_notify,
                            sender,
                            ..event()
                        };
                        let s = NotifySettings {
                            enabled,
                            do_not_disturb,
                            from_own_accounts,
                            ..defaults()
                        };
                        // "Each account has its own
                        // do-not-disturb"; "Events sent by another local
                        // account's user ID do not notify by default".
                        let own_sender = OWN.contains(&sender);
                        let expected = push_notify
                            && enabled
                            && !do_not_disturb
                            && (!own_sender || from_own_accounts);
                        let answer = decide_notification(&ev, s, &OWN, &[]);
                        let is_shown = matches!(answer, NotifyAnswer::Show(_));
                        assert_eq!(is_shown, expected, "{ev:?} {s:?}");
                        assert!(!matches!(answer, NotifyAnswer::Merge(_)));
                        shown_count += u32::from(is_shown);
                    }
                }
            }
        }
    }
    assert_eq!(shown_count, 3);
}

#[test]
fn nt1_each_switch_gives_its_own_reason() {
    let silent =
        |ev: EventFacts<'static>, s: NotifySettings| match decide_notification(&ev, s, &OWN, &[]) {
            NotifyAnswer::Silent(reason) => reason,
            other => panic!("expected nothing shown, got {other:?}"),
        };
    let quiet = EventFacts {
        push_notify: false,
        ..event()
    };
    assert_eq!(silent(quiet, defaults()), Silence::PushRules);
    let off = NotifySettings {
        enabled: false,
        ..defaults()
    };
    assert_eq!(silent(event(), off), Silence::Disabled);
    let dnd = NotifySettings {
        do_not_disturb: true,
        ..defaults()
    };
    assert_eq!(silent(event(), dnd), Silence::DoNotDisturb);
    let own = EventFacts {
        sender: 900,
        ..event()
    };
    assert_eq!(silent(own, defaults()), Silence::OwnAccount);
}

#[test]
fn nt2_content_follows_the_level_and_encryption() {
    for content in LEVELS {
        for encrypted in BOOLS {
            let ev = EventFacts {
                encrypted,
                ..event()
            };
            // The table is of the rule before NT-21, which is NT-21 with
            // `notifications.details.show_encrypted_text` off.
            let s = NotifySettings {
                content,
                encrypted_text: false,
                ..defaults()
            };
            let n = shown(decide_notification(&ev, s, &OWN, &[]));
            // "`generic` shows "New message" and the local account label,
            // with no sender and no body"; "no content for encrypted rooms".
            let (sender, text) = match (content, encrypted) {
                (ContentLevel::Generic, _) => (None, "New message"),
                (ContentLevel::Sender, _) | (ContentLevel::Full, true) => {
                    (Some(SENDER), "New message")
                }
                (ContentLevel::Full, false) => (Some(SENDER), BODY),
            };
            assert_eq!(n.sender, sender, "{content:?} encrypted={encrypted}");
            assert_eq!(n.text, text, "{content:?} encrypted={encrypted}");
        }
    }
}

#[test]
fn nt7_label_and_image_follow_their_settings() {
    for show_account in BOOLS {
        for images in BOOLS {
            for content in LEVELS {
                let s = NotifySettings {
                    show_account,
                    images,
                    content,
                    ..defaults()
                };
                let n = shown(decide_notification(&event(), s, &OWN, &[]));
                assert_eq!(
                    n.accounts,
                    [Named {
                        account: AcctRef::new(1),
                        room: 10,
                        label: show_account,
                    }]
                );
                // An image is the sender's: never at `generic`.
                assert_eq!(n.image, images && content != ContentLevel::Generic);
            }
        }
    }
}

#[test]
fn nt4_nt8_a_shared_event_shows_one_notification_for_both_accounts() {
    let first_settings = NotifySettings {
        content: ContentLevel::Full,
        images: true,
        ..defaults()
    };
    // Account 1 receives the event first: a new notification that opens its
    // own (account, room).
    let first = shown(decide_notification(&event(), first_settings, &OWN, &[]));
    assert_eq!(first.text, BODY);
    assert_eq!(first.opens.account, AcctRef::new(1));
    assert_eq!(first.opens.room, 10);
    let mut already: Vec<Shown> = vec![first.record];

    // Account 2 receives the same event in its own room key: "kyubi shows
    // one notification with both markers".
    let second_event = EventFacts {
        account: AcctRef::new(2),
        room: 20,
        ..event()
    };
    let second_settings = NotifySettings {
        show_account: false,
        ..defaults()
    };
    let second = merged(decide_notification(
        &second_event,
        second_settings,
        &OWN,
        &already,
    ));
    assert_eq!(
        second.accounts,
        [
            Named {
                account: AcctRef::new(1),
                room: 10,
                label: true,
            },
            Named {
                account: AcctRef::new(2),
                room: 20,
                label: false,
            },
        ]
    );
    // The merged notification is cut to what account 2's `generic` allows.
    assert_eq!(second.sender, None);
    assert_eq!(second.text, "New message");
    assert!(!second.image);
    // It still opens the context it opened before.
    assert_eq!(second.opens.account, AcctRef::new(1));
    assert_eq!(second.opens.room, 10);
    already.push(second.record);

    // Neither account shows anything more for the event.
    for (ev, s) in [(event(), first_settings), (second_event, second_settings)] {
        let again = decide_notification(&ev, s, &OWN, &already);
        assert!(matches!(again, NotifyAnswer::Silent(Silence::AlreadyNamed)));
    }
    // Another event is a notification of its own.
    let other = EventFacts {
        event: SharedEvent { room: 40, id: 8 },
        ..event()
    };
    let n = shown(decide_notification(&other, first_settings, &OWN, &already));
    assert_eq!(n.accounts.len(), 1);
}

#[test]
fn nt9_a_thread_reply_is_put_to_the_thread_rules() {
    let modes = [
        ThreadNotify::Subscribed,
        ThreadNotify::All,
        ThreadNotify::Mentions,
    ];
    let subscriptions = [
        Subscription::Unavailable,
        Subscription::Unknown,
        Subscription::Unsubscribed,
        Subscription::Subscribed,
    ];
    for mode in modes {
        for subscription in subscriptions {
            for push_highlight in BOOLS {
                let ev = EventFacts {
                    push_highlight,
                    thread: Some(ThreadReply { mode, subscription }),
                    ..event()
                };
                // features-and-mscs.md: a reply notifies when it mentions
                // the user, in every thread under `all`, and under
                // `subscribed` in a thread the server says the account is
                // subscribed to.
                let follows = match mode {
                    ThreadNotify::All => true,
                    ThreadNotify::Subscribed => subscription == Subscription::Subscribed,
                    ThreadNotify::Mentions => false,
                };
                let expected = push_highlight || follows;
                let answer = decide_notification(&ev, defaults(), &OWN, &[]);
                match answer {
                    NotifyAnswer::Show(_) => assert!(expected, "{mode:?} {subscription:?}"),
                    NotifyAnswer::Silent(Silence::Thread) => {
                        assert!(!expected, "{mode:?} {subscription:?}");
                    }
                    other => panic!("unexpected answer {other:?}"),
                }
            }
        }
    }
    // The same event outside a thread is not put to the thread rules.
    let plain = decide_notification(&event(), defaults(), &OWN, &[]);
    assert!(matches!(plain, NotifyAnswer::Show(_)));
}

#[test]
fn nt5_the_badge_counts_unmuted_accounts_and_never_wraps() {
    let counts = |highlights, muted| AccountCounts { highlights, muted };
    assert_eq!(badge_total(&[]), 0);
    assert_eq!(
        badge_total(&[counts(5, false), counts(7, true), counts(2, false)]),
        7
    );
    assert_eq!(badge_total(&[counts(7, true)]), 0);
    assert_eq!(
        badge_total(&[counts(u64::MAX, false), counts(3, false)]),
        u64::MAX
    );
    assert_eq!(
        badge_total(&[counts(u64::MAX - 1, false), counts(1, false)]),
        u64::MAX
    );
}

/// NT-10, NT-14: over every run of four things heard from a session's
/// start, an event is reported exactly when it is a timeline event and a
/// state that follows a completed sync was heard before it. The rule is
/// written here apart from the specification.
#[test]
fn nt10_nt14_nothing_is_reported_before_the_first_completed_sync() {
    let states = [
        ListState::Init,
        ListState::SettingUp,
        ListState::Recovering,
        ListState::Running,
        ListState::Error,
        ListState::Terminated,
    ];
    let mut things = vec![
        Passed::Flagged(FlaggedAs::Sync),
        Passed::Flagged(FlaggedAs::Stripped),
    ];
    things.extend(states.map(Passed::State));
    let mut reported = 0_u32;
    for a in &things {
        for b in &things {
            for c in &things {
                for d in &things {
                    let run = [*a, *b, *c, *d];
                    // Every event is dated at the session's start, so NT-16
                    // holds none back here.
                    let mut session = NotifySession::start(Some(7));
                    let mut synced = false;
                    for passed in run {
                        let stepped = session.step(passed, Some(7));
                        session = stepped.session;
                        let expected = synced && passed == Passed::Flagged(FlaggedAs::Sync);
                        assert_eq!(stepped.reports, expected, "{run:?}");
                        reported += u32::from(stepped.reports);
                        synced = synced
                            || matches!(
                                passed,
                                Passed::State(
                                    ListState::SettingUp
                                        | ListState::Recovering
                                        | ListState::Running
                                )
                            );
                    }
                }
            }
        }
    }
    assert!(reported > 0);
    // The first sync's own events: flagged while the list is still `Init`.
    let first = NotifySession::start(Some(7)).step(Passed::State(ListState::Init), None);
    let backlog = first
        .session
        .step(Passed::Flagged(FlaggedAs::Sync), Some(7));
    assert!(!backlog.reports);
    let done = backlog
        .session
        .step(Passed::State(ListState::SettingUp), None);
    assert!(
        done.session
            .step(Passed::Flagged(FlaggedAs::Sync), Some(7))
            .reports
    );
}

/// NT-16 (D65, D69): once a sync of the session has completed, a timeline
/// event is reported exactly when the session's start and the event's time
/// are both known and the event is not more than five minutes, 300,000
/// milliseconds, older than the start. The rule is written here apart from
/// the specification, over 128-bit numbers, for every pair of a start and a
/// time from a table that holds the edges: exactly five minutes older is
/// reported, a millisecond more is not, and nothing wraps at either end of
/// the clock.
#[test]
fn nt16_only_an_event_more_than_five_minutes_older_is_held_back() {
    let times = [
        None,
        Some(0),
        Some(1),
        Some(299_999),
        Some(300_000),
        Some(300_001),
        Some(1_000_000),
        Some(1_299_999),
        Some(1_300_000),
        Some(1_300_001),
        Some(u64::MAX - 300_001),
        Some(u64::MAX - 300_000),
        Some(u64::MAX),
    ];
    for started in times {
        for sent in times {
            let synced = NotifySession::start(started)
                .step(Passed::State(ListState::Running), None)
                .session;
            let expected = matches!(
                (started, sent),
                (Some(start), Some(at)) if u128::from(start) <= u128::from(at) + 300_000
            );
            let stepped = synced.step(Passed::Flagged(FlaggedAs::Sync), sent);
            assert_eq!(stepped.reports, expected, "{started:?} {sent:?}");
            // The start stays what it was: the same event is answered the
            // same way after any number of steps, whatever they heard.
            let later = stepped
                .session
                .step(Passed::Flagged(FlaggedAs::Sync), Some(u64::MAX))
                .session
                .step(Passed::State(ListState::Error), Some(0))
                .session
                .step(Passed::Flagged(FlaggedAs::Sync), sent);
            assert_eq!(later.reports, expected, "{started:?} {sent:?} later");
            // NT-10 and NT-14 still hold an event back whatever its time.
            let early = NotifySession::start(started).step(Passed::Flagged(FlaggedAs::Sync), sent);
            assert!(!early.reports, "before the first completed sync");
            let invite = early
                .session
                .step(Passed::State(ListState::Running), None)
                .session
                .step(Passed::Flagged(FlaggedAs::Stripped), sent);
            assert!(!invite.reports, "an invite's stripped state");
        }
    }
    // A state of the room list is never reported, whatever is passed as its
    // time.
    let state = NotifySession::start(Some(0)).step(Passed::State(ListState::Running), Some(5));
    assert!(!state.reports);
    // The edges, spelled out: five minutes older is reported, a millisecond
    // more is not, and an event dated after the start always is.
    let reports = |started: u64, sent: u64| {
        NotifySession::start(Some(started))
            .step(Passed::State(ListState::Running), None)
            .session
            .step(Passed::Flagged(FlaggedAs::Sync), Some(sent))
            .reports
    };
    assert!(reports(1_300_000, 1_000_000), "exactly five minutes older");
    assert!(!reports(1_300_001, 1_000_000), "a millisecond more");
    assert!(reports(1_000_000, 1_000_000), "dated at the start");
    assert!(reports(0, u64::MAX), "dated in the future");
    assert!(
        !reports(u64::MAX, 0),
        "the oldest event of the latest session"
    );
    assert!(
        reports(300_000, 0),
        "a session five minutes after the epoch"
    );
}

/// NT-17: a timed "do not disturb" holds exactly until its length in
/// minutes has passed since it was set, with no wrap at the largest times;
/// none holds while it is off, and one without an end always does. The
/// rule is written here over 128-bit numbers, apart from the
/// specification.
#[test]
fn nt17_a_timed_do_not_disturb_holds_exactly_until_its_end() {
    let times = [
        0,
        1,
        999,
        1_000,
        59_999,
        60_000,
        60_999,
        61_000,
        61_001,
        u64::MAX - 1,
        u64::MAX,
    ];
    let lengths = [
        0,
        1,
        2,
        60,
        u64::MAX / 60_000,
        u64::MAX / 60_000 + 1,
        u64::MAX,
    ];
    for now in times {
        assert!(!dnd_holds(DoNotDisturb::Off, now));
        assert!(dnd_holds(DoNotDisturb::UntilExit, now));
        for set_at in times {
            for minutes in lengths {
                let end = u128::from(set_at) + u128::from(minutes) * 60_000;
                assert_eq!(
                    dnd_holds(DoNotDisturb::Timed { set_at, minutes }, now),
                    u128::from(now) < end,
                    "set at {set_at} for {minutes} minutes, at {now}"
                );
            }
        }
    }
    // One minute set at 1,000: its last millisecond, and the first after.
    let minute = DoNotDisturb::Timed {
        set_at: 1_000,
        minutes: 1,
    };
    assert!(dnd_holds(minute, 1_000));
    assert!(dnd_holds(minute, 60_999));
    assert!(!dnd_holds(minute, 61_000));
}

/// NT-18: an account's count is the sum of its rooms' highlight counts,
/// held at the largest `u64` and never wrapped, and the badge total over
/// accounts counted so is the sum over every room of the accounts that are
/// not muted, held the same way. The sums are written here over 128-bit
/// numbers, apart from the specification.
#[test]
fn nt18_an_accounts_count_is_the_sum_of_its_rooms() {
    let none: [u64; 0] = [];
    assert_eq!(account_counts(&none, false).highlights, 0);
    assert_eq!(account_counts(&[2, 0, 3], false).highlights, 5);
    assert_eq!(account_counts(&[u64::MAX, 1], false).highlights, u64::MAX);
    assert!(account_counts(&[4], true).muted);
    assert!(!account_counts(&[4], false).muted);
    let lists: [&[u64]; 5] = [
        &[],
        &[1, 2, 3],
        &[u64::MAX - 5, 5],
        &[u64::MAX - 5, 6],
        &[u64::MAX, u64::MAX],
    ];
    let capped = |sum: u128| u64::try_from(sum).unwrap_or(u64::MAX);
    for a in lists {
        for b in lists {
            for muted_a in BOOLS {
                for muted_b in BOOLS {
                    let accounts = [account_counts(a, muted_a), account_counts(b, muted_b)];
                    let mut rooms = 0_u128;
                    for (list, muted) in [(a, muted_a), (b, muted_b)] {
                        assert_eq!(
                            account_counts(list, muted).highlights,
                            capped(list.iter().map(|c| u128::from(*c)).sum())
                        );
                        if !muted {
                            rooms += list.iter().map(|c| u128::from(*c)).sum::<u128>();
                        }
                    }
                    assert_eq!(badge_total(&accounts), capped(rooms), "{a:?} {b:?}");
                }
            }
        }
    }
}

/// NT-19 (D64): a session whose automation endpoint started withholds its
/// notifications and every other session posts them; a process is read as
/// posting only when that is what it chose, and one that never chose
/// withholds.
#[test]
fn nt19_only_a_process_that_chose_to_post_delivers() {
    assert_eq!(delivery_for(true), Delivery::Withheld);
    assert_eq!(delivery_for(false), Delivery::System);
    assert_eq!(delivery_of(None), Delivery::Withheld);
    assert_eq!(delivery_of(Some(Delivery::Withheld)), Delivery::Withheld);
    assert_eq!(delivery_of(Some(Delivery::System)), Delivery::System);
    for automation in BOOLS {
        assert_eq!(
            delivery_of(Some(delivery_for(automation))) == Delivery::System,
            !automation
        );
    }
}

/// NT-11: a room counts as encrypted unless it is known not to be, so the
/// notification of a room whose state is unknown carries no message text
/// at any level ("no content for encrypted rooms").
#[test]
fn nt11_a_room_of_unknown_encryption_counts_as_encrypted() {
    assert!(counts_as_encrypted(RoomEncryption::Encrypted, false));
    assert!(counts_as_encrypted(RoomEncryption::Unknown, false));
    assert!(!counts_as_encrypted(RoomEncryption::NotEncrypted, false));
    // An event that came encrypted does, whatever the room's state (D503).
    assert!(counts_as_encrypted(RoomEncryption::NotEncrypted, true));
    for level in LEVELS {
        let ev = EventFacts {
            encrypted: counts_as_encrypted(RoomEncryption::Unknown, false),
            ..event()
        };
        // With `notifications.details.show_encrypted_text` off: the rule before
        // NT-21.
        let s = NotifySettings {
            content: level,
            encrypted_text: false,
            ..defaults()
        };
        let n = shown(decide_notification(&ev, s, &OWN, &[]));
        assert_eq!(n.text, "New message", "{level:?}");
    }
}

/// Every setting absent: an actor without a settings route.
fn absent() -> NotifyReads {
    NotifyReads {
        enabled: Read::Absent,
        content: Read::Absent,
        images: Read::Absent,
        show_account: Read::Absent,
        from_own_accounts: Read::Absent,
        threads_notify: Read::Absent,
        encrypted_text: Read::Absent,
        show_room: Read::Absent,
    }
}

/// NT-12: with nothing to read the settings are configuration.md's
/// defaults and `subscribed`; a value read is used as read; the account's
/// own switches pass through; and one failed read, whichever, gives
/// nothing.
#[test]
fn nt12_an_unread_setting_reports_nothing_and_an_absent_one_takes_its_default() {
    let read = settings_as_read(absent(), false).expect("the defaults");
    assert_eq!(read.settings, defaults());
    assert_eq!(read.threads_notify, ThreadNotify::Subscribed);
    for do_not_disturb in BOOLS {
        let read = settings_as_read(absent(), do_not_disturb).expect("the defaults");
        assert_eq!(read.settings.do_not_disturb, do_not_disturb);
    }
    let all = NotifyReads {
        enabled: Read::Value(false),
        content: Read::Value(ContentLevel::Full),
        images: Read::Value(true),
        show_account: Read::Value(false),
        from_own_accounts: Read::Value(true),
        threads_notify: Read::Value(ThreadNotify::Mentions),
        // The two settings of NT-23 are read as their defaults here; they
        // have a test of their own (`nt23_the_two_settings_are_taken_as_read`).
        encrypted_text: Read::Value(true),
        show_room: Read::Value(false),
    };
    let read = settings_as_read(all, false).expect("every setting read");
    assert_eq!(
        read.settings,
        NotifySettings {
            enabled: false,
            content: ContentLevel::Full,
            images: true,
            show_account: false,
            from_own_accounts: true,
            encrypted_text: true,
            show_room: false,
            do_not_disturb: false,
        }
    );
    assert_eq!(read.threads_notify, ThreadNotify::Mentions);
    for failed in 0..6 {
        let mut reads = absent();
        match failed {
            0 => reads.enabled = Read::Failed,
            1 => reads.content = Read::Failed,
            2 => reads.images = Read::Failed,
            3 => reads.show_account = Read::Failed,
            4 => reads.from_own_accounts = Read::Failed,
            _ => reads.threads_notify = Read::Failed,
        }
        assert!(settings_as_read(reads, false).is_none(), "setting {failed}");
    }
}

/// NT-13: an event is put to the thread rules exactly when it is a reply
/// in a thread and the threads module is active for its room; the
/// account's answer stands in only where the room's is not known.
#[test]
fn nt13_the_thread_rules_apply_where_the_module_is_active() {
    for in_thread in BOOLS {
        for account in BOOLS {
            assert_eq!(
                thread_rules_apply(in_thread, None, account),
                in_thread && account
            );
            for room in BOOLS {
                assert_eq!(
                    thread_rules_apply(in_thread, Some(room), account),
                    in_thread && room
                );
            }
        }
    }
}

/// The names of an account whose user ID is not known.
fn labelled(label: Option<&str>) -> AccountNames {
    AccountNames {
        drawn: None,
        label: label.map(str::to_owned),
    }
}

/// NT-25, by D96: the desktop reads an account's user ID in the title of a
/// notification that names it alone, and its label where the ID is not
/// known or several accounts share the notification; a snapshot reads
/// labels only. An account that hides its name has none in any title.
#[test]
fn nt25_a_user_id_stands_only_in_the_desktop_title_of_one_account() {
    let names = |n: u32| AccountNames {
        drawn: Some(format!("@user{n}:hs.test")),
        label: Some(format!("Account {n}")),
    };
    let first = shown(decide_notification(&event(), defaults(), &OWN, &[]));
    let title =
        |n: &Notification<'_>, all: &[AccountNames], reader| posted_text(n, all, reader).title;
    let one = [names(1)];
    assert_eq!(title(&first, &one, TitleReader::Desktop), "@user1:hs.test");
    assert_eq!(title(&first, &one, TitleReader::Snapshot), "Account 1");
    let unknown = [labelled(Some("Account 1"))];
    assert_eq!(title(&first, &unknown, TitleReader::Desktop), "Account 1");

    let second = EventFacts {
        account: AcctRef::new(2),
        room: 20,
        ..event()
    };
    for (show_account, expected) in [(true, "Account 1, Account 2"), (false, "Account 1")] {
        let settings = NotifySettings {
            show_account,
            ..defaults()
        };
        let both = merged(decide_notification(
            &second,
            settings,
            &OWN,
            &[first.record],
        ));
        for reader in [TitleReader::Desktop, TitleReader::Snapshot] {
            assert_eq!(title(&both, &[names(1), names(2)], reader), expected);
        }
    }
}

/// NT-4 (bug B63): one event is an event ID in one room. The same ID in
/// another room, and another ID in the same room, are shown apart.
#[test]
fn nt4_an_event_id_in_another_room_is_another_event() {
    let first = shown(decide_notification(&event(), defaults(), &OWN, &[]));
    for room in [40, 41] {
        for id in [7, 8] {
            for account in [1, 2] {
                let ev = EventFacts {
                    account: AcctRef::new(account),
                    event: SharedEvent { room, id },
                    ..event()
                };
                let answer = decide_notification(&ev, defaults(), &OWN, &[first.record]);
                match (room == 40 && id == 7, account) {
                    (true, 1) => assert!(matches!(answer, NotifyAnswer::Silent(_))),
                    (true, _) => assert!(matches!(answer, NotifyAnswer::Merge(_))),
                    (false, _) => assert!(matches!(answer, NotifyAnswer::Show(_))),
                }
            }
        }
    }
}

/// NT-15: the title is the labels of the accounts named with their label,
/// in the order named and separated by a comma and a space; the body is
/// the text, behind the sender and a colon when the sender is named.
#[test]
fn nt15_the_posted_text_holds_what_the_notification_names() {
    let label = |n: u32| labelled(Some(&format!("Account {n}")));
    let first = shown(decide_notification(&event(), defaults(), &OWN, &[]));
    let record = first.record;
    let posted = posted_text(&first, &[label(1)], TitleReader::Desktop);
    assert_eq!(posted.title, "Account 1");
    assert_eq!(posted.body, "New message", "`generic` names no sender");
    let full = NotifySettings {
        content: ContentLevel::Full,
        ..defaults()
    };
    let alone = shown(decide_notification(&event(), full, &OWN, &[]));
    assert_eq!(
        posted_text(&alone, &[label(1)], TitleReader::Desktop).body,
        format!("{SENDER}: {BODY}")
    );
    let sender = NotifySettings {
        content: ContentLevel::Sender,
        ..defaults()
    };
    let named = shown(decide_notification(&event(), sender, &OWN, &[]));
    assert_eq!(
        posted_text(&named, &[label(1)], TitleReader::Desktop).body,
        format!("{SENDER}: New message")
    );
    // A second account merged in: both labels, in the order named.
    let second = EventFacts {
        account: AcctRef::new(2),
        room: 20,
        ..event()
    };
    let both = merged(decide_notification(&second, full, &OWN, &[record]));
    assert_eq!(
        posted_text(&both, &[label(1), label(2)], TitleReader::Desktop).title,
        "Account 1, Account 2"
    );
    // An account the window has no label for is left out, and so is one
    // whose context hides its label.
    assert_eq!(
        posted_text(&both, &[labelled(None), label(2)], TitleReader::Desktop).title,
        "Account 2"
    );
    assert_eq!(
        posted_text(&both, &[label(1)], TitleReader::Desktop).title,
        "Account 1"
    );
    assert_eq!(posted_text(&both, &[], TitleReader::Desktop).title, "");
    let hidden = NotifySettings {
        show_account: false,
        ..full
    };
    let both = merged(decide_notification(&second, hidden, &OWN, &[record]));
    assert_eq!(
        posted_text(&both, &[label(1), label(2)], TitleReader::Desktop).title,
        "Account 1"
    );
}

// ---- The two notification settings (NT-21 to NT-24), D77 ----
//
// The tests that do not come from the specification, written by neither
// Verus role, against the owner's answer to Q136 (2026-12-12, D78): "Whether
// `full` shows the decrypted text of an encrypted room is a room-scope
// setting (default: shown), and whether a notification names its room is
// another (default: not named)". Left out, as readings of Q265 still open:
// two accounts whose settings differ (1), the room named at `generic` and
// `sender` (2), a merged notification's room name as another account holds
// it (3), where in the posted text the name goes (4), a room of unknown
// encryption (5) and the two settings with nothing read (6). The actor's
// part waits until the actor reads the two settings, which is held on Q265.

/// A room name no other field of the tests holds.
const ROOM_NAME: &str = "the garden room";

/// NT-21: the NT-2 table again with `notifications.details.show_encrypted_text` on
/// and off: only `full` shows the text, and for an encrypted room only with
/// the setting on.
#[expect(
    clippy::match_same_arms,
    reason = "each arm cites the design sentence its answer comes from"
)]
#[test]
fn nt21_the_text_of_an_encrypted_room_follows_its_setting() {
    for content in LEVELS {
        for encrypted in BOOLS {
            for encrypted_text in BOOLS {
                let ev = EventFacts {
                    encrypted,
                    ..event()
                };
                let s = NotifySettings {
                    content,
                    encrypted_text,
                    ..defaults()
                };
                let n = shown(decide_notification(&ev, s, &OWN, &[]));
                let case = format!("{content:?} encrypted={encrypted} setting={encrypted_text}");
                let (sender, text) = match (content, encrypted, encrypted_text) {
                    // "`generic` shows "New message" and the local account
                    // label, with no sender and no body".
                    (ContentLevel::Generic, _, _) => (None, "New message"),
                    (ContentLevel::Sender, _, _) => (Some(SENDER), "New message"),
                    (ContentLevel::Full, false, _) => (Some(SENDER), BODY),
                    // Q136: whether `full` shows the decrypted text of an
                    // encrypted room is the setting.
                    (ContentLevel::Full, true, true) => (Some(SENDER), BODY),
                    (ContentLevel::Full, true, false) => (Some(SENDER), "New message"),
                };
                assert_eq!(n.sender, sender, "{case}");
                assert_eq!(n.text, text, "{case}");
            }
        }
    }
}

/// NT-22: the room is named under `notifications.details.show_room` on, and not
/// under it off at any content level; a room with no name is not named.
#[expect(
    clippy::match_same_arms,
    reason = "each arm cites the design sentence its answer comes from"
)]
#[test]
fn nt22_the_room_is_named_where_its_setting_allows_it() {
    for content in LEVELS {
        for show_room in BOOLS {
            for room_name in ["", ROOM_NAME] {
                let ev = EventFacts {
                    room_name,
                    ..event()
                };
                let s = NotifySettings {
                    content,
                    show_room,
                    ..defaults()
                };
                let n = shown(decide_notification(&ev, s, &OWN, &[]));
                let case = format!("{content:?} setting={show_room} name={room_name:?}");
                let expected = match (show_room, room_name.is_empty(), content) {
                    // Q136: "whether a notification names its room is
                    // another" setting, "default: not named".
                    (false, _, _) => Some(None),
                    // A room with no name has none to show.
                    (true, true, _) => Some(None),
                    (true, false, ContentLevel::Full) => Some(Some(ROOM_NAME)),
                    // At `generic` and `sender`: Q265 (2).
                    (true, false, ContentLevel::Generic | ContentLevel::Sender) => None,
                };
                if let Some(room) = expected {
                    assert_eq!(n.room, room, "{case}");
                }
            }
        }
    }
}

/// NT-21, NT-22: two accounts receive one event of an encrypted room, both
/// at `full`, under the two settings both on and both off. Where both
/// allow it the merged notification shows the text and names the room;
/// where neither does it shows neither. A pair of differing settings is
/// Q265 (1), and the same content level for both keeps Q136's open cut of
/// two levels out.
#[test]
fn nt21_nt22_two_accounts_that_agree_on_both_settings() {
    let ev = EventFacts {
        encrypted: true,
        room_name: ROOM_NAME,
        ..event()
    };
    let second = EventFacts {
        account: AcctRef::new(2),
        room: 20,
        ..ev
    };
    for allowed in BOOLS {
        let s = NotifySettings {
            content: ContentLevel::Full,
            encrypted_text: allowed,
            show_room: allowed,
            ..defaults()
        };
        let first = shown(decide_notification(&ev, s, &OWN, &[]));
        let both = merged(decide_notification(&second, s, &OWN, &[first.record]));
        let (text, room) = if allowed {
            (BODY, Some(ROOM_NAME))
        } else {
            ("New message", None)
        };
        assert_eq!((first.text, first.room), (text, room), "alone, {allowed}");
        assert_eq!((both.text, both.room), (text, room), "merged, {allowed}");
    }
}

/// NT-23: each of the two settings read as a value is used as read, and a
/// failed read of either gives nothing, as NT-12 has it for every other
/// notification setting. The other one is read as a value, so that no case
/// rests on the defaults with nothing read (Q265 (6)).
#[test]
fn nt23_the_two_settings_are_taken_as_read() {
    for encrypted_text in BOOLS {
        for show_room in BOOLS {
            let reads = NotifyReads {
                encrypted_text: Read::Value(encrypted_text),
                show_room: Read::Value(show_room),
                ..absent()
            };
            let read = settings_as_read(reads, false).expect("both read");
            assert_eq!(
                (read.settings.encrypted_text, read.settings.show_room),
                (encrypted_text, show_room)
            );
        }
        for which in ["encrypted_text", "show_room"] {
            let failed = if which == "show_room" {
                NotifyReads {
                    encrypted_text: Read::Value(encrypted_text),
                    show_room: Read::Failed,
                    ..absent()
                }
            } else {
                NotifyReads {
                    encrypted_text: Read::Failed,
                    show_room: Read::Value(encrypted_text),
                    ..absent()
                }
            };
            assert!(
                settings_as_read(failed, false).is_none(),
                "{which} failed, the other {encrypted_text}"
            );
        }
    }
}

/// NT-24: what is posted carries the room's name where the notification
/// names its room, with the account's label shown and without; and does
/// not where it names none. Where in the posted text the name goes is
/// Q265 (4).
#[test]
fn nt24_the_posted_text_carries_the_room_it_names() {
    let ev = EventFacts {
        room_name: ROOM_NAME,
        ..event()
    };
    for show_room in BOOLS {
        let s = NotifySettings {
            content: ContentLevel::Full,
            show_room,
            ..defaults()
        };
        let n = shown(decide_notification(&ev, s, &OWN, &[]));
        for labels in [
            vec![labelled(Some("Account 1"))],
            vec![labelled(None)],
            vec![],
        ] {
            let posted = posted_text(&n, &labels, TitleReader::Desktop);
            let carried = posted.title.contains(ROOM_NAME) || posted.body.contains(ROOM_NAME);
            assert_eq!(carried, show_room, "setting={show_room} labels={labels:?}");
        }
    }
}

/// What a reader of the freedesktop.org bodies makes of `markup`: the text,
/// with the three entities turned back. None for a tag or for an `&` that
/// starts none of them.
fn read_markup(markup: &str) -> Option<String> {
    let mut text = String::new();
    let mut rest = markup;
    while let Some(first) = rest.chars().next() {
        let (read, left) = match first {
            '<' | '>' => return None,
            '&' => [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>')]
                .into_iter()
                .find_map(|(entity, meant)| Some((meant, rest.strip_prefix(entity)?)))?,
            other => (other, rest.strip_prefix(other)?),
        };
        text.push(read);
        rest = left;
    }
    Some(text)
}

/// NT-26 (D321): a body that holds a link, an image or an entity of its own
/// is posted as text that shows them.
#[test]
fn nt26_a_link_in_a_body_is_shown_and_not_made() {
    for (body, markup) in [
        ("plain, é 日本", "plain, é 日本"),
        (
            "Bob: <a href=\"https://example.org\">here</a>",
            "Bob: &lt;a href=\"https://example.org\"&gt;here&lt;/a&gt;",
        ),
        ("1 < 2 && 3 > 2", "1 &lt; 2 &amp;&amp; 3 &gt; 2"),
        ("&lt;b&gt;", "&amp;lt;b&amp;gt;"),
        ("", ""),
    ] {
        assert_eq!(body_as_markup(body), markup);
    }
}

proptest! {
    /// NT-26: whatever the body holds, its markup has no tag and no entity
    /// but the three, and reads as the body.
    #[test]
    fn nt26_a_body_reads_as_itself(body in "([&<>;a-z\"é日]|&amp;|&lt;|&gt;|<b>){0,40}") {
        prop_assert_eq!(read_markup(&body_as_markup(&body)), Some(body));
    }
}

// ---- The account actor's facts (`kyubi_matrix::account::notify`), T0 ----

/// Mock-server tests of the facts the actor reports for an event the push
/// rules flag (D62). Every identifier is synthetic.
pub(crate) mod facts {
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use futures_util::{Stream, StreamExt as _};
    use kyubi_core::notify::{ContentLevel, ListState};
    use kyubi_matrix::account::Threading;
    use kyubi_matrix::account::actor::AccountEvent;
    use kyubi_matrix::account::levels::Levels;
    use kyubi_matrix::account::mark_read::{MarkRead, MarkReader, ReadRoom};
    use kyubi_matrix::account::notify::{
        NotifyFacts, ProfileIds, ReadPart, ThreadsActive, Watch, watch_from,
    };
    use kyubi_matrix::account::own_deleted::{self, OwnDeleted};
    use kyubi_matrix::account::own_reads::{KeptNews, KeptReceipt};
    use kyubi_matrix::account::own_users::{OwnUsers, ProfileUsers};
    use kyubi_matrix::account::room_settings::{RoomRequest, RoomSettingsLookups, RoomsOwn};
    use kyubi_matrix::account::rows::Keys;
    use kyubi_matrix::account::unread::SentReceipts;
    use kyubi_matrix::storage::{AcctId, StoreKey};
    use matrix_sdk::Client;
    use matrix_sdk::ruma::events::receipt::{ReceiptThread, ReceiptType};
    use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent, AnyTimelineEvent};
    use matrix_sdk::ruma::push::Ruleset;
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{RoomId, device_id, event_id, room_id, user_id};
    use matrix_sdk::test_utils::mocks::{MatrixMockServer, RoomMessagesResponseTemplate};
    use matrix_sdk_base::crypto::{EncryptionSettings, OlmMachine};
    use matrix_sdk_test::JoinedRoomBuilder;
    use matrix_sdk_test::event_factory::EventFactory;
    use serde_json::{Value, json};
    use tokio::sync::mpsc;

    use crate::mock_server::Server;
    use crate::restore::MemoryStore;

    const SENDER: &str = "@carol:hs.test";
    /// The mock client's own user, `MockClientBuilder`'s default.
    const OWN: &str = "@example:localhost";

    fn room() -> &'static RoomId {
        room_id!("!notify:hs.test")
    }

    /// A message that mentions the account, so that it notifies at the level
    /// a room has where nothing is set (D500).
    fn message(id: &str, sender: &str, body: &str) -> Raw<AnySyncTimelineEvent> {
        serde_json::from_value(json!({
            "type": "m.room.message",
            "event_id": id,
            "sender": sender,
            "origin_server_ts": 1_000,
            "content": {
                "msgtype": "m.text", "body": body, "m.mentions": { "user_ids": [OWN] },
            },
        }))
        .expect("a raw event")
    }

    fn state(value: Value) -> Raw<AnySyncStateEvent> {
        serde_json::from_value(value).expect("a raw state event")
    }

    fn member(user: &str, name: &str) -> Raw<AnySyncStateEvent> {
        state(json!({
            "type": "m.room.member",
            "state_key": user,
            "event_id": format!("$member-{name}:hs.test"),
            "sender": user,
            "origin_server_ts": 0,
            "content": { "membership": "join", "displayname": name },
        }))
    }

    fn encryption() -> Raw<AnySyncStateEvent> {
        state(json!({
            "type": "m.room.encryption",
            "state_key": "",
            "event_id": "$encryption:hs.test",
            "sender": SENDER,
            "origin_server_ts": 0,
            "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }))
    }

    /// A settings route that answers each key from `values`, and nothing
    /// for a key it does not hold, except that quiet hours and levels it does
    /// not name have their defaults.
    fn lookups(values: HashMap<&'static str, Value>) -> RoomSettingsLookups {
        let values = with_defaults(values);
        let (route, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                answer(request, &values);
            }
        });
        route
    }

    /// `values`, with the defaults of the settings every lookup asks for.
    fn with_defaults(mut values: HashMap<&'static str, Value>) -> HashMap<&'static str, Value> {
        for (key, default) in [
            ("notifications.quiet.hours", json!(false)),
            ("notifications.quiet.from", json!("22:00")),
            ("notifications.quiet.to", json!("08:00")),
            ("notifications.quiet.days", json!(["monday"])),
            ("notifications.quiet.whole_days", json!([])),
            ("notifications.messages.level", json!("mentions")),
            ("notifications.messages.room_mentions", json!("mention")),
            ("notifications.messages.direct_level", json!("all")),
            ("notifications.messages.follow_other_apps", json!(true)),
            ("notifications.details.show_encrypted_text", json!(true)),
            ("notifications.details.show_room", json!(false)),
        ] {
            values.entry(key).or_insert(default);
        }
        values
    }

    /// Answers a lookup from `values`.
    fn answer(request: RoomRequest, values: &HashMap<&'static str, Value>) {
        let request = match request {
            RoomRequest::Rooms(lookup) => {
                let level = RoomsOwn {
                    value: values[lookup.key.as_str()].clone(),
                    own: false,
                    locked: false,
                    certain: true,
                };
                let _answered = lookup.reply.send(vec![Some(level); lookup.rooms.len()]);
                return;
            }
            other => other,
        };
        let Some(lookup) = request.into_lookup() else {
            return;
        };
        let answer = lookup
            .keys
            .iter()
            .map(|k| values.get(k.as_str()).cloned())
            .collect();
        let _answered = lookup.reply.send(answer);
    }

    /// A route on which each setting has its default, and every room `level`,
    /// set outside of it.
    fn at_level(level: &str) -> RoomSettingsLookups {
        lookups(values_at(level))
    }

    /// The settings behind [`at_level`].
    fn values_at(level: &str) -> HashMap<&'static str, Value> {
        HashMap::from([
            ("notifications.messages.enabled", json!(true)),
            ("notifications.details.content", json!("generic")),
            ("notifications.details.images", json!(false)),
            ("notifications.details.show_account", json!(true)),
            ("notifications.messages.from_own_accounts", json!(false)),
            ("notifications.messages.level", json!(level)),
        ])
    }

    /// Carol's machine, which encrypts for the room and hands its keys over
    /// when the test says.
    struct Carol(OlmMachine);

    impl Carol {
        async fn new() -> Self {
            let machine = OlmMachine::new(user_id!("@carol:hs.test"), device_id!("CAROL")).await;
            machine
                .share_room_key(room(), std::iter::empty(), EncryptionSettings::default())
                .await
                .expect("a session");
            Self(machine)
        }

        /// A message of hers, encrypted.
        async fn says(&self, id: &str, mention: bool) -> Raw<AnySyncTimelineEvent> {
            let users: &[&str] = if mention { &[OWN] } else { &[] };
            let content = json!({
                "msgtype": "m.text", "body": id, "m.mentions": { "user_ids": users },
            });
            let content = Raw::from_json_string(content.to_string()).expect("content");
            let encrypted = self
                .0
                .encrypt_room_event_raw(room(), "m.room.message", &content)
                .await
                .expect("encrypted");
            serde_json::from_value(json!({
                "type": "m.room.encrypted", "event_id": id, "sender": SENDER,
                "origin_server_ts": 1_000, "content": encrypted.content,
            }))
            .expect("a raw event")
        }

        /// Gives the client her keys.
        async fn gives_keys(&self, client: &Client) {
            let keys = self.0.store().export_room_keys(|_| true).await;
            let machine = client.olm_machine_for_testing().await;
            let store = machine.as_ref().expect("a machine").store();
            store
                .import_exported_room_keys(keys.expect("her keys"), |_, _| {})
                .await
                .expect("imported");
        }
    }

    /// D500: at "Mentions and keywords" a message that comes before its key
    /// is asked about once it is decrypted, so a mention still notifies, and
    /// says that it is one; another message stays silent. What the user has
    /// read or somebody deleted by then does not.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_mention_notifies_when_its_key_comes_late() {
        for gone in ["", "read", "kept", "deleted"] {
            let server = Server::new().await;
            let ids = ProfileIds::default();
            let route = Some(at_level("mentions"));
            let (news, kept) = KeptNews::new();
            let threads = ThreadsActive::default();
            let start = Some(0);
            let account = account_with(&server, &ids, route, synced(), start, threads, None, kept);
            let (client, mut rx) = account.await;
            let carol = Carol::new().await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_state_event(encryption())
                        .add_timeline_event(carol.says("$mention:hs.test", true).await)
                        .add_timeline_event(carol.says("$plain:hs.test", false).await),
                )
                .await;
            assert!(next(&mut rx).await.is_none(), "nobody can say yet");
            let factory = EventFactory::new();
            let after = JoinedRoomBuilder::new(room());
            match gone {
                "read" => {
                    let receipt = factory.read_receipts().add(
                        event_id!("$plain:hs.test"),
                        client.user_id().expect("logged in"),
                        ReceiptType::ReadPrivate,
                        ReceiptThread::Unthreaded,
                    );
                    server
                        .sync_room(&client, after.add_receipt(receipt.into_event()))
                        .await;
                }
                // D522: read here, and no homeserver was told.
                "kept" => {
                    let keys = Keys::default();
                    let read = ReadRoom {
                        room: keys.room(room()),
                        threads: Vec::new(),
                    };
                    let (done, mut marked) = mpsc::unbounded_channel();
                    let reader = MarkReader {
                        client: client.clone(),
                        keys,
                        ids: Some(ids.clone()),
                        settings: None,
                        threaded: true,
                        news: Some(news.clone()),
                        sent: SentReceipts::default(),
                    };
                    reader
                        .run(MarkRead {
                            rooms: vec![read],
                            turn: None,
                            stop: None,
                            alone: false,
                            done,
                        })
                        .await;
                    let marked = marked.recv().await.expect("an answer");
                    assert!(marked.read.is_ok(), "it is read");
                }
                "deleted" => {
                    let redaction = factory
                        .redaction(event_id!("$mention:hs.test"))
                        .sender(user_id!("@carol:hs.test"))
                        .event_id(event_id!("$gone:hs.test"));
                    server
                        .sync_room(&client, after.add_timeline_event(redaction))
                        .await;
                }
                _ => {}
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
            carol.gives_keys(&client).await;
            let told = next(&mut rx).await;
            if gone.is_empty() {
                let told = told.expect("the mention notifies");
                assert!(told.push_highlight && told.body == "$mention:hs.test");
            } else {
                assert!(told.is_none(), "{gone}");
            }
            assert!(next(&mut rx).await.is_none(), "the other one does not");
        }
    }

    /// What the inbox alone is told until a quiet while, and "notified" for
    /// what is not told to it alone.
    async fn unread(rx: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Vec<(String, bool)> {
        let mut all = Vec::new();
        while let Ok(Some(event)) = tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
            match event {
                AccountEvent::Unread(facts) => all.push((facts.body, facts.push_highlight)),
                AccountEvent::Notification(_) => all.push(("notified".to_owned(), false)),
                _ => {}
            }
        }
        all
    }

    /// D434: a mention that waited before the session started and comes
    /// before its key reaches the inbox once it is decrypted, and notifies
    /// nobody. Where the room is at "All messages" it is there before, without
    /// its text.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_mention_that_waited_is_not_lost_for_want_of_its_key() {
        for (level, before) in [("mentions", vec![]), ("all", vec![(String::new(), false)])] {
            let server = Server::new().await;
            let ids = ProfileIds::default();
            let (states, mut told) = mpsc::unbounded_channel();
            let states_come = futures_util::stream::poll_fn(move |cx| told.poll_recv(cx));
            let route = Some(at_level(level));
            let (client, mut rx) = account(&server, &ids, route, states_come).await;
            let carol = Carol::new().await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_state_event(encryption())
                        .add_timeline_event(carol.says("$mention:hs.test", true).await),
                )
                .await;
            for state in [ListState::SettingUp, ListState::Running] {
                states.send(state).expect("the task listens");
            }
            assert_eq!(unread(&mut rx).await, before, "{level}");
            carol.gives_keys(&client).await;
            let mention = ("$mention:hs.test".to_owned(), true);
            assert_eq!(unread(&mut rx).await, [mention], "{level}");
        }
    }

    /// D503: a message that came encrypted is one of the encrypted ones, also
    /// where the homeserver says that the room has no encryption; one that
    /// came in the clear there is not.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_that_came_encrypted_counts_as_one_in_every_room() {
        let server = Server::new().await;
        server.mock_room_state_encryption().plain().mount().await;
        let ids = ProfileIds::default();
        let route = Some(at_level("all"));
        let (client, mut rx) = account(&server, &ids, route, synced()).await;
        let carol = Carol::new().await;
        let here = || JoinedRoomBuilder::new(room());
        let known = server
            .sync_room(&client, here().add_state_event(member(OWN, "Me")))
            .await;
        known.request_encryption_state().await.expect("its state");
        let state = known.encryption_state();
        assert!(!state.is_encrypted() && !state.is_unknown());
        carol.gives_keys(&client).await;
        for (event, encrypted) in [
            (carol.says("$sealed:hs.test", false).await, true),
            (said("clear"), false),
        ] {
            server
                .sync_room(&client, here().add_timeline_event(event))
                .await;
            let told = next(&mut rx).await.expect("it notifies");
            assert!(!told.body.is_empty(), "its text is known");
            assert_eq!(told.encrypted, encrypted, "{}", told.body);
        }
    }

    /// The same for one whose key comes late, and for one that a sync left out
    /// and a request brought.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_late_or_missed_message_that_came_encrypted_counts_as_one() {
        let server = Server::new().await;
        server.mock_room_state_encryption().plain().mount().await;
        let ids = ProfileIds::default();
        let route = Some(at_level("mentions"));
        let (client, mut rx) = account(&server, &ids, route, synced()).await;
        let carol = Carol::new().await;
        let here = || JoinedRoomBuilder::new(room());
        let late = carol.says("$late:hs.test", true).await;
        let first = here()
            .add_state_event(member(OWN, "Me"))
            .add_timeline_event(late.clone());
        let known = server.sync_room(&client, first).await;
        known.request_encryption_state().await.expect("its state");
        assert!(!known.encryption_state().is_encrypted());
        assert!(next(&mut rx).await.is_none(), "nobody can say yet");
        carol.gives_keys(&client).await;
        let told = next(&mut rx).await.expect("the late one");
        assert!(told.encrypted && told.body == "$late:hs.test");

        let missed = carol.says("$missed:hs.test", true).await;
        server
            .mock_room_messages()
            .ok(older(vec![missed, late], "start"))
            .expect(1)
            .mount()
            .await;
        server.sync_room(&client, cut_short("newest")).await;
        let told = next(&mut rx).await.expect("the missed one");
        assert!(told.encrypted && told.body == "$missed:hs.test");
    }

    /// B501: a message that is held back while its room's gap is asked about,
    /// and is deleted meanwhile, is not reported.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_deleted_while_it_is_held_back_is_not_reported() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        server
            .mock_room_messages()
            .with_delay(Duration::from_secs(2))
            .ok(older(vec![said("missed"), said("heard")], "start"))
            .expect(1)
            .mount()
            .await;
        server.sync_room(&client, cut_short("newest")).await;
        let redaction = EventFactory::new()
            .redaction(event_id!("$newest:hs.test"))
            .sender(user_id!("@carol:hs.test"))
            .event_id(event_id!("$gone:hs.test"));
        let after = JoinedRoomBuilder::new(room()).add_timeline_event(redaction);
        server.sync_room(&client, after).await;
        assert_eq!(texts(&mut rx).await, ["missed"]);
    }

    /// An event that a sync brings again, as when a room is opened, is not
    /// asked about again: a level raised since does not make old messages
    /// notify.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_event_heard_before_does_not_notify_at_a_new_level() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let level = Arc::new(Mutex::new("mentions"));
        let (route, mut asked) = RoomSettingsLookups::channel();
        let now = Arc::clone(&level);
        tokio::spawn(async move {
            while let Some(request) = asked.recv().await {
                let values = with_defaults(values_at(*now.lock().expect("the level")));
                answer(request, &values);
            }
        });
        let (client, mut rx) = account(&server, &ids, Some(route), synced()).await;
        let plain = |id: &str| -> Raw<AnySyncTimelineEvent> {
            serde_json::from_value(json!({
                "type": "m.room.message", "event_id": id, "sender": SENDER,
                "origin_server_ts": 1_000, "content": { "msgtype": "m.text", "body": id },
            }))
            .expect("a raw event")
        };
        let part = || JoinedRoomBuilder::new(room()).add_state_event(member(OWN, "Me"));
        let old = "$old:hs.test";
        server
            .sync_room(&client, part().add_timeline_event(plain(old)))
            .await;
        assert!(next(&mut rx).await.is_none(), "no mention");
        *level.lock().expect("the level") = "all";
        let again = part()
            .add_timeline_event(plain(old))
            .add_timeline_event(plain("$new:hs.test"));
        server.sync_room(&client, again).await;
        let told = next(&mut rx).await.expect("the new one notifies");
        assert_eq!(told.body, "$new:hs.test");
        assert!(next(&mut rx).await.is_none(), "the old one does not");
    }

    /// NL-3 in the actor: what each level lets through of an ordinary
    /// message, a mention, a notice, a reply in a thread and a mention
    /// deleted since. A rule another client made for the room comes before
    /// the level set outside it, and what it holds back is heard of where
    /// the room is set to more (D500).
    #[tokio::test(flavor = "multi_thread")]
    async fn a_level_lets_through_what_it_names() {
        let id = room().as_str();
        let muted = json!({ "override": [{
            "rule_id": id, "default": false, "enabled": true, "actions": [],
            "conditions": [{ "kind": "event_match", "key": "room_id", "pattern": id }],
        }] });
        let mentions = json!({ "room": [{
            "rule_id": id, "default": false, "enabled": true, "actions": [],
        }] });
        let every: &[&str] = &["plain", "mention", "reply"];
        let few: &[&str] = &["mention", "reply"];
        let cases = [
            ("all", Value::Null, every),
            ("mentions", Value::Null, few),
            ("quiet", Value::Null, few),
            ("mute", Value::Null, &[]),
            ("all", muted, &[]),
            ("all", mentions, few),
        ];
        for (level, more, expected) in cases {
            let server = Server::new().await;
            let ids = ProfileIds::default();
            let threads = ThreadsActive::default();
            threads.set(true);
            let route = Some(at_level(level));
            let (client, mut rx) =
                account_from(&server, &ids, route, synced(), Some(0), threads).await;
            if let Some(more) = more.as_object() {
                let own = client.user_id().expect("logged in");
                let mut rules =
                    serde_json::to_value(Ruleset::server_default(own)).expect("the defaults");
                for (kind, more) in more {
                    let defaults = rules[kind].as_array().cloned().unwrap_or_default();
                    let more = more.as_array().cloned().expect("a list");
                    rules[kind] = more.into_iter().chain(defaults).collect();
                }
                let rules = json!({ "type": "m.push_rules", "content": { "global": rules } });
                server
                    .mock_sync()
                    .ok_and_run(&client, |builder| {
                        builder.add_custom_global_account_data(rules);
                    })
                    .await;
            }
            let event = |name: &str, content: Value| -> Raw<AnySyncTimelineEvent> {
                serde_json::from_value(json!({
                    "type": "m.room.message", "event_id": format!("${name}:hs.test"),
                    "sender": SENDER, "origin_server_ts": 1_000, "content": content,
                }))
                .expect("a raw event")
            };
            let text = |body: &str| json!({ "msgtype": "m.text", "body": body });
            let notice = json!({ "msgtype": "m.notice", "body": "notice" });
            let mut reply = text("reply");
            reply["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": "$root:hs.test" });
            let gone: Raw<AnySyncTimelineEvent> = serde_json::from_value(json!({
                "type": "m.room.message", "event_id": "$gone:hs.test", "sender": SENDER,
                "origin_server_ts": 1_000, "content": {},
                "unsigned": { "redacted_because": {
                    "type": "m.room.redaction", "event_id": "$why:hs.test", "sender": SENDER,
                    "origin_server_ts": 1_000, "content": { "redacts": "$gone:hs.test" },
                } },
            }))
            .expect("a raw event");
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(event("plain", text("plain")))
                        .add_timeline_event(message("$mention:hs.test", SENDER, "mention"))
                        .add_timeline_event(event("notice", notice))
                        .add_timeline_event(gone)
                        .add_timeline_event(event("reply", reply)),
                )
                .await;
            let mut heard = Vec::new();
            while let Some(facts) = next(&mut rx).await {
                assert_eq!(facts.push_highlight, facts.body == "mention");
                heard.push(facts.body);
            }
            assert_eq!(heard, expected, "{level}, {more}");
        }
    }

    /// D506: a message to everyone is reported as a mention or as an ordinary
    /// message, as the setting says, and as one to everyone alone. One that
    /// names the account too is a mention either way.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_message_to_everyone_counts_as_the_setting_says() {
        let said = |name: &str, mentions: Value| -> Raw<AnySyncTimelineEvent> {
            serde_json::from_value(json!({
                "type": "m.room.message", "event_id": format!("${name}:hs.test"),
                "sender": SENDER, "origin_server_ts": 1_000,
                "content": { "msgtype": "m.text", "body": name, "m.mentions": mentions },
            }))
            .expect("a raw event")
        };
        let plain = ("plain", false, false);
        let both = ("both", true, false);
        for (level, setting, expected) in [
            ("mentions", "mention", vec![("all", true, true), both]),
            ("mentions", "message", vec![both]),
            ("all", "message", vec![plain, ("all", false, true), both]),
            ("mute", "mention", vec![]),
        ] {
            let server = Server::new().await;
            let ids = ProfileIds::default();
            let mut values = values_at(level);
            values.insert("notifications.messages.room_mentions", json!(setting));
            let (client, mut rx) = account(&server, &ids, Some(lookups(values)), synced()).await;
            // Without it the SDK takes nobody to have the power to do so.
            let create = state(json!({
                "type": "m.room.create", "state_key": "", "event_id": "$create:hs.test",
                "sender": SENDER, "origin_server_ts": 0,
                "content": { "creator": SENDER, "room_version": "10" },
            }));
            let power = state(json!({
                "type": "m.room.power_levels", "state_key": "", "event_id": "$power:hs.test",
                "sender": SENDER, "origin_server_ts": 0, "content": { "users": { SENDER: 100 } },
            }));
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_state_event(create)
                        .add_state_event(power)
                        .add_timeline_event(said("plain", json!({})))
                        .add_timeline_event(said("all", json!({ "room": true })))
                        .add_timeline_event(said(
                            "both",
                            json!({ "room": true, "user_ids": [OWN] }),
                        )),
                )
                .await;
            let mut heard = Vec::new();
            while let Some(facts) = next(&mut rx).await {
                assert_eq!(facts.loud, facts.push_highlight);
                heard.push((facts.body, facts.push_highlight, facts.everyone));
            }
            let heard: Vec<_> = heard.iter().map(|(b, h, e)| (b.as_str(), *h, *e)).collect();
            assert_eq!(heard, expected, "{level} {setting}");
        }
    }

    /// D509 (B505): a reply from a client that quotes the answered message in
    /// the text, and does not say whom it mentions, notifies as a mention
    /// where it answers the account, and not where it answers somebody whose
    /// user ID holds the account's name.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_reply_to_a_namesake_is_no_mention() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let route = Some(at_level("mentions"));
        let (client, mut rx) = account(&server, &ids, route, synced()).await;
        let own = client.user_id().expect("logged in");
        let mut rules = serde_json::to_value(Ruleset::server_default(own)).expect("the defaults");
        rules["content"] = json!([{
            "rule_id": ".m.rule.contains_user_name", "default": true, "enabled": true,
            "pattern": own.localpart(), "actions": ["notify", { "set_tweak": "highlight" }],
        }]);
        let rules = json!({ "type": "m.push_rules", "content": { "global": rules } });
        server
            .mock_sync()
            .ok_and_run(&client, |builder| {
                builder.add_custom_global_account_data(rules);
            })
            .await;
        let namesake = format!("@{}:other.test", own.localpart());
        let event = |sender: &str, name: &str, content: Value| -> Raw<AnySyncTimelineEvent> {
            serde_json::from_value(json!({
                "type": "m.room.message", "event_id": format!("${name}:hs.test"),
                "sender": sender, "origin_server_ts": 1_000, "content": content,
            }))
            .expect("a raw event")
        };
        let text = |body: &str| json!({ "msgtype": "m.text", "body": body });
        let reply = |to: &str, author: &str, body: &str| {
            let mut content = text(&format!("> <{author}> tea?\n\n{body}"));
            content["m.relates_to"] =
                json!({ "m.in_reply_to": { "event_id": format!("${to}:hs.test") } });
            content
        };
        let to_namesake = reply("theirs", &namesake, "to the namesake");
        let to_own = reply("mine", own.as_str(), "to the account");
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(event(own.as_str(), "mine", text("tea?")))
                    .add_timeline_event(event(&namesake, "theirs", text("tea?")))
                    .add_timeline_event(event(SENDER, "first", to_namesake))
                    .add_timeline_event(event(SENDER, "second", to_own)),
            )
            .await;
        let told = next(&mut rx).await.expect("the answer notifies");
        assert!(told.push_highlight && told.body.contains("to the account"));
        assert!(next(&mut rx).await.is_none(), "the other does not");
    }

    /// The states of a room list whose first sync has completed, and
    /// that reports nothing more.
    fn synced() -> impl Stream<Item = ListState> + Send + 'static {
        futures_util::stream::iter([ListState::SettingUp]).chain(futures_util::stream::pending())
    }

    /// An account on `server` whose notification task runs with `ids`,
    /// `route` and the room list's `states`, and the events it reports. Its
    /// session started at the epoch, so no event of these tests is older
    /// (NT-16).
    async fn account(
        server: &MatrixMockServer,
        ids: &ProfileIds,
        route: Option<RoomSettingsLookups>,
        states: impl Stream<Item = ListState> + Send + 'static,
    ) -> (Client, mpsc::UnboundedReceiver<AccountEvent>) {
        account_from(
            server,
            ids,
            route,
            states,
            Some(0),
            ThreadsActive::default(),
        )
        .await
    }

    /// B268: the manager's list of the profile's accounts says whose events
    /// are the user's own, so an account that has not started yet counts and
    /// a removed one does not.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_account_that_has_not_started_counts_as_the_users_own() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let own_users = OwnUsers::new();
        let (waiting, removed) = (AcctId::new_random(), AcctId::new_random());
        own_users.record(waiting, "p", user_id!("@carol:hs.test"));
        own_users.record(removed, "p", user_id!("@gone:hs.test"));
        own_users.forget(removed);
        ids.add_own(user_id!("@gone:hs.test"));
        let (client, mut rx) = account_with(
            &server,
            &ids,
            None,
            synced(),
            Some(0),
            ThreadsActive::default(),
            Some(own_users.profile("p")),
            KeptNews::new().1,
        )
        .await;
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(message("$m1:hs.test", SENDER, "from my phone")),
            )
            .await;
        let facts = next(&mut rx).await.expect("reported");
        assert_eq!(facts.own, [facts.sender], "the sender is the user's own");
    }

    /// B267: a reply in a thread that does not decrypt is put to the thread
    /// rules, as a message is.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_thread_reply_that_does_not_decrypt_is_put_to_the_thread_rules() {
        let encrypted = json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "AwgAEnACgAkLmt6qF84IK++J7UDH2Za1YVchHyprqTqsg2yyOwAtHaZTwyNg37afzg8f3r9IsN9r4RNFg7MaZencUJe4qvELiDiopUjy5wYVDAtqdBzer5bWRD9ldxp1FLgbQvBcjkkywYjCsmsq6+hArELd9oAQZnGKn/qLsK+5uNX3PaWzDRC9wZPQvWYYPCTov3jCwXKTPsLKIiTrcCXDqMvnn8m+T3zF/I2zqxg158tnUwWWIw51UO",
            "device_id": "DEVICE",
            "sender_key": "DeHIg4gwhClxzFYcmNntPNF9YtsdZbmMy8+3kzCMXHA",
            "session_id": "gM8i47Xhu0q52xLfgUXzanCMpLinoyVyH7R58cBuVBU",
            "m.relates_to": { "rel_type": "m.thread", "event_id": "$root:hs.test" },
        });
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let threads = ThreadsActive::default();
        threads.set(true);
        let (client, mut rx) = account_from(&server, &ids, None, synced(), Some(0), threads).await;
        let reply: Raw<AnySyncTimelineEvent> = serde_json::from_value(json!({
            "type": "m.room.encrypted",
            "event_id": "$reply:hs.test",
            "sender": SENDER,
            "origin_server_ts": 1_000,
            "content": encrypted,
        }))
        .expect("a raw event");
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(reply),
            )
            .await;
        let facts = next(&mut rx).await.expect("the reply is reported");
        assert!(facts.thread.is_some());
    }

    thread_local! {
        /// Where the next account made on this thread hears that older
        /// messages of a room are wanted.
        static FURTHER: Cell<Option<mpsc::UnboundedReceiver<kyubi_matrix::account::look::LookFurther>>> =
            const { Cell::new(None) };
    }

    /// Has the next account made on this thread, which is the test's own,
    /// take what the user asks for from `further`.
    pub(crate) fn ask_next_account_through(
        further: mpsc::UnboundedReceiver<kyubi_matrix::account::look::LookFurther>,
    ) {
        FURTHER.set(Some(further));
    }

    /// [`account`], for a session that started at `started`, with the
    /// threads module's answers in `threads`.
    pub(crate) async fn account_from(
        server: &MatrixMockServer,
        ids: &ProfileIds,
        route: Option<RoomSettingsLookups>,
        states: impl Stream<Item = ListState> + Send + 'static,
        started: Option<u64>,
        threads: ThreadsActive,
    ) -> (Client, mpsc::UnboundedReceiver<AccountEvent>) {
        let (_, kept) = KeptNews::new();
        account_with(server, ids, route, states, started, threads, None, kept).await
    }

    /// [`account_from`], with the manager's list of the profile's accounts
    /// and the receipts that are kept here.
    #[expect(clippy::too_many_arguments, reason = "what a test chooses")]
    async fn account_with(
        server: &MatrixMockServer,
        ids: &ProfileIds,
        route: Option<RoomSettingsLookups>,
        states: impl Stream<Item = ListState> + Send + 'static,
        started: Option<u64>,
        threads: ThreadsActive,
        own_users: Option<ProfileUsers>,
        kept: mpsc::UnboundedReceiver<KeptReceipt>,
    ) -> (Client, mpsc::UnboundedReceiver<AccountEvent>) {
        let client = server.client_builder().build().await;
        let (events, rx) = mpsc::unbounded_channel();
        let further = FURTHER
            .take()
            .unwrap_or_else(|| mpsc::unbounded_channel().1);
        let acct = AcctId::new_random();
        let key = StoreKey::create(&MemoryStore::default(), acct).expect("a store key");
        let (_, hears, _, follow) = OwnDeleted::start(own_deleted::Parts {
            client: client.clone(),
            acct,
            keys: Keys::default(),
            ids: ids.clone(),
            own_users: own_users.clone(),
            lookups: None,
            events: events.clone(),
            key: Arc::new(key),
        })
        .await;
        tokio::spawn(follow);
        let task = watch_from(
            Watch {
                acct,
                client: client.clone(),
                keys: Keys::default(),
                ids: ids.clone(),
                own_users,
                lookups: route.clone(),
                levels: Levels::new(client.clone(), acct, route),
                threads,
                threading: Threading::On {
                    subscriptions: false,
                },
                quiet: None,
                further,
                events,
                kept,
                deletions: Some(hears),
            },
            states,
            started,
        );
        tokio::spawn(task);
        // The task hears the list's state before the test's first sync.
        tokio::time::sleep(Duration::from_millis(200)).await;
        (client, rx)
    }

    /// The next facts reported, or `None` after a quiet while.
    async fn next(rx: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Option<NotifyFacts> {
        loop {
            match tokio::time::timeout(Duration::from_secs(3), rx.recv()).await {
                Ok(Some(AccountEvent::Notification(facts))) => return Some(*facts),
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return None,
            }
        }
    }

    /// NT-16 (D65, D69) in the actor: a flagged event whose
    /// `origin_server_ts` is more than five minutes older than the session's
    /// start is not reported, though a sync of the session has completed;
    /// one dated exactly five minutes before the start is, as is one dated
    /// a little before it, at it or after it; and a session whose start is
    /// not known reports none. The test's messages are dated 1,000.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_event_more_than_five_minutes_older_than_the_session_is_not_reported() {
        let ids = ProfileIds::default();
        for (started, reported) in [
            (Some(301_001), false),
            (Some(301_000), true),
            (Some(1_001), true),
            (Some(1_000), true),
            (Some(999), true),
            (None, false),
        ] {
            let server = Server::new().await;
            let threads = ThreadsActive::default();
            let (client, mut rx) =
                account_from(&server, &ids, None, synced(), started, threads).await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(message("$dated:hs.test", SENDER, "dated 1000")),
                )
                .await;
            assert_eq!(
                next(&mut rx).await.is_some(),
                reported,
                "a session that started at {started:?}"
            );
        }
    }

    /// A message the default push rules flag is reported, with the
    /// sender's display name, the text, the room's encryption and the
    /// registered defaults where no settings route exists.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_flagged_message_is_reported_as_plain_facts() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account(&server, &ids, None, synced()).await;
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_state_event(member(SENDER, "Carol"))
                    .add_state_event(encryption())
                    .add_timeline_event(message("$m1:hs.test", SENDER, "hello there")),
            )
            .await;
        let facts = next(&mut rx).await.expect("the message is reported");
        assert!(facts.push_notify);
        assert!(facts.encrypted);
        assert_eq!(facts.sender_name, "Carol");
        assert_eq!(facts.body, "hello there");
        assert_eq!(facts.thread, None);
        assert_eq!(facts.settings.content, ContentLevel::Generic);
        assert!(facts.settings.enabled && facts.settings.show_account);
        assert!(!facts.settings.images && !facts.settings.from_own_accounts);
        let own = client.user_id().expect("logged in");
        assert_eq!(facts.own, [ids.user(own)]);
        assert_eq!(facts.sender, ids.user(user_id!("@carol:hs.test")));
    }

    /// Bug B63: the profile's name for an event is its room's and its own.
    #[test]
    fn an_event_id_in_two_rooms_is_two_events_of_the_profile() {
        let ids = ProfileIds::default();
        let (here, there) = (room_id!("!here:hs.test"), room_id!("!there:hs.test"));
        let event = event_id!("$one:hs.test");
        assert_eq!(ids.event(here, event), ids.event(here, event));
        assert_ne!(ids.event(here, event), ids.event(there, event));
        assert_ne!(
            ids.event(here, event),
            ids.event(here, event_id!("$two:hs.test"))
        );
    }

    /// The settings come from the room-scope route; a setting the route
    /// cannot read reports nothing, so no notification shows more than
    /// the settings allow.
    #[tokio::test(flavor = "multi_thread")]
    async fn settings_come_from_the_route_and_an_unread_one_reports_nothing() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let full = HashMap::from([
            ("notifications.messages.enabled", json!(true)),
            ("notifications.details.content", json!("full")),
            ("notifications.details.images", json!(false)),
            ("notifications.details.show_account", json!(false)),
            ("notifications.messages.from_own_accounts", json!(true)),
        ]);
        let (client, mut rx) = account(&server, &ids, Some(lookups(full)), synced()).await;
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(message("$m1:hs.test", SENDER, "one")),
            )
            .await;
        let facts = next(&mut rx).await.expect("reported");
        assert_eq!(facts.settings.content, ContentLevel::Full);
        assert!(!facts.settings.show_account && facts.settings.from_own_accounts);

        let server = Server::new().await;
        let unread = HashMap::from([("notifications.messages.enabled", json!(true))]);
        let (client, mut rx) = account(&server, &ids, Some(lookups(unread)), synced()).await;
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(message("$m2:hs.test", SENDER, "two")),
            )
            .await;
        assert!(
            next(&mut rx).await.is_none(),
            "nothing without the settings"
        );
    }

    /// D78: whether the text of an encrypted room is shown, and whether the
    /// room is named, come with the facts as the settings say; one that
    /// cannot be read reports nothing, so no text reaches a notification
    /// because the setting that holds it back was not read.
    #[tokio::test(flavor = "multi_thread")]
    async fn encrypted_text_and_the_rooms_name_follow_their_settings() {
        const TEXT: &str = "notifications.details.show_encrypted_text";
        const NAME: &str = "notifications.details.show_room";
        for (text, name, given) in [
            (json!(true), json!(false), Some((true, false))),
            (json!(false), json!(true), Some((false, true))),
            (json!("no"), json!(true), None),
            (json!(false), Value::Null, None),
        ] {
            let mut values = values_at("mentions");
            values.insert("notifications.details.content", json!("full"));
            values.insert(TEXT, text.clone());
            values.insert(NAME, name.clone());
            let server = Server::new().await;
            let ids = ProfileIds::default();
            let (client, mut rx) = account(&server, &ids, Some(lookups(values)), synced()).await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_state_event(encryption())
                        .add_timeline_event(message("$m1:hs.test", SENDER, "one")),
                )
                .await;
            let read = next(&mut rx)
                .await
                .map(|facts| (facts.settings.encrypted_text, facts.settings.show_room));
            assert_eq!(read, given, "{TEXT} = {text}, {NAME} = {name}");
        }
    }

    /// D503: the facts carry the name a room was given. A room without one
    /// has none there: the name computed for it is the other person's, whom
    /// `generic` does not name, or the room's address.
    #[tokio::test(flavor = "multi_thread")]
    async fn only_a_name_the_room_was_given_is_reported() {
        let given = state(json!({
            "type": "m.room.name", "state_key": "", "event_id": "$name:hs.test",
            "sender": OWN, "origin_server_ts": 0, "content": { "name": "Garden" },
        }));
        let address = state(json!({
            "type": "m.room.canonical_alias", "state_key": "", "event_id": "$alias:hs.test",
            "sender": OWN, "origin_server_ts": 0, "content": { "alias": "#garden:hs.test" },
        }));
        for (extra, name) in [(Some(given), "Garden"), (Some(address), ""), (None, "")] {
            let server = Server::new().await;
            let ids = ProfileIds::default();
            let (client, mut rx) = account(&server, &ids, None, synced()).await;
            let mut joined = JoinedRoomBuilder::new(room())
                .add_state_event(member(OWN, "Me"))
                .add_state_event(member(SENDER, "Carol"));
            if let Some(extra) = extra {
                joined = joined.add_state_event(extra);
            }
            let joined = joined.add_timeline_event(message("$m1:hs.test", SENDER, "one"));
            server.sync_room(&client, joined).await;
            let facts = next(&mut rx).await.expect("reported");
            assert_eq!(facts.room_name, name);
        }
    }

    /// D341: the quiet hours of the event's room come with its facts, and
    /// one of their settings that cannot be read reports nothing, as with
    /// the others.
    #[tokio::test(flavor = "multi_thread")]
    async fn quiet_hours_come_with_the_facts() {
        let ids = ProfileIds::default();
        for (from, read) in [("17:30", true), ("half past five", false)] {
            let values = HashMap::from([
                ("notifications.messages.enabled", json!(true)),
                ("notifications.details.content", json!("full")),
                ("notifications.details.images", json!(false)),
                ("notifications.details.show_account", json!(true)),
                ("notifications.messages.from_own_accounts", json!(false)),
                ("notifications.quiet.hours", json!(true)),
                ("notifications.quiet.from", json!(from)),
                ("notifications.quiet.whole_days", json!(["sunday"])),
            ]);
            let server = Server::new().await;
            let (client, mut rx) = account(&server, &ids, Some(lookups(values)), synced()).await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(message("$quiet:hs.test", SENDER, "hush")),
                )
                .await;
            let hours = next(&mut rx).await.map(|facts| facts.hours);
            assert_eq!(hours.is_some(), read, "from {from}");
            if let Some(hours) = hours {
                assert!(hours.on);
                assert_eq!((hours.from, hours.to), (17 * 60 + 30, 8 * 60));
                assert_eq!(hours.days, [true, false, false, false, false, false, false]);
                assert!(hours.whole_days[6] && !hours.whole_days[0]);
            }
        }
    }

    /// D504: an account at `mute` reports nothing, not even a mention, in a
    /// room without a level of its own.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_muted_account_reports_nothing() {
        let ids = ProfileIds::default();
        for (level, reported) in [("mute", false), ("quiet", true)] {
            let server = Server::new().await;
            let route = Some(at_level(level));
            let (client, mut rx) = account(&server, &ids, route, synced()).await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(message("$muted:hs.test", SENDER, "hush")),
                )
                .await;
            assert_eq!(next(&mut rx).await.is_some(), reported, "{level}");
        }
    }

    /// Two accounts of one profile name one event and one sender by the
    /// same numbers (NT-3 and NT-4 compare them); another profile numbers
    /// its own.
    #[tokio::test(flavor = "multi_thread")]
    async fn one_profile_names_an_event_once_for_every_account() {
        // Unconstrained, or a mock dropped by `sync_room` or a dropped
        // server can wait for ever: its lock is not served in a poll that
        // has used tokio's budget up.
        tokio::task::unconstrained(two_accounts_one_event()).await;
    }

    /// The body of [`one_profile_names_an_event_once_for_every_account`].
    async fn two_accounts_one_event() {
        let first = Server::new().await;
        let second = Server::new().await;
        let ids = ProfileIds::default();
        let (a, mut a_rx) = account(&first, &ids, None, synced()).await;
        let (b, mut b_rx) = account(&second, &ids, None, synced()).await;
        for (server, client) in [(&first, &a), (&second, &b)] {
            server
                .sync_room(
                    client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(message("$shared:hs.test", SENDER, "both")),
                )
                .await;
        }
        let seen_a = next(&mut a_rx).await.expect("a reports it");
        let seen_b = next(&mut b_rx).await.expect("b reports it");
        assert_eq!(seen_a.event, seen_b.event);
        assert_eq!(seen_a.sender, seen_b.sender);
        // Another profile's interner holds none of this profile's users.
        let other = ProfileIds::default();
        assert_eq!(other.own(), Vec::<u64>::new());
        assert_eq!(seen_a.own, ids.own());
    }

    /// A reply in thread `root` of the test's room.
    fn thread_reply(id: &str, root: &str, body: &str) -> Raw<AnySyncTimelineEvent> {
        serde_json::from_value(json!({
            "type": "m.room.message",
            "event_id": id,
            "sender": SENDER,
            "origin_server_ts": 1_000,
            "content": {
                "msgtype": "m.text",
                "body": body,
                "m.mentions": { "user_ids": [OWN] },
                "m.relates_to": {
                    "rel_type": "m.thread",
                    "event_id": root,
                    "is_falling_back": true,
                    "m.in_reply_to": { "event_id": root },
                },
            },
        }))
        .expect("a raw event")
    }

    /// NT-13 in the actor: a reply in a thread is put to the thread rules
    /// by the gate's answer for its room where the account holds one, and
    /// by the account's answer where it holds none, as after the gate
    /// dropped the room's answer.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_rooms_answer_decides_where_it_is_known() {
        let ids = ProfileIds::default();
        // (the room's answer, the account's answer, put to the rules)
        let cases = [
            (Some(true), false, true),
            (Some(false), true, false),
            (None, true, true),
            (None, false, false),
        ];
        for (at, (room_active, account_active, applies)) in cases.into_iter().enumerate() {
            let server = Server::new().await;
            let threads = ThreadsActive::default();
            threads.set(account_active);
            let keys_room = kyubi_matrix::account::rows::RoomKey(1);
            // The task's interner gives the test's only room the first key.
            threads.set_room(keys_room, Some(!applies));
            threads.set_room(keys_room, room_active);
            let (client, mut rx) =
                account_from(&server, &ids, None, synced(), Some(0), threads).await;
            let reply = format!("$reply{at}:hs.test");
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(message("$root:hs.test", OWN, "a root"))
                        .add_timeline_event(thread_reply(&reply, "$root:hs.test", "in a thread")),
                )
                .await;
            // The root, which the push rules may flag too, is not the reply.
            let facts = loop {
                let facts = next(&mut rx).await.expect("the reply is reported");
                if facts.body == "in a thread" {
                    break facts;
                }
            };
            assert_eq!(facts.room, keys_room, "the room's first key");
            assert_eq!(
                facts.thread.is_some(),
                applies,
                "room {room_active:?}, account {account_active}"
            );
        }
    }

    /// The next thing the inbox is told of reading or a deletion, or `None`
    /// after a quiet while.
    async fn next_reading(rx: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Option<AccountEvent> {
        loop {
            match tokio::time::timeout(Duration::from_secs(3), rx.recv()).await {
                Ok(Some(event @ (AccountEvent::ReadUpTo { .. } | AccountEvent::Deleted(_)))) => {
                    return Some(event);
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => return None,
            }
        }
    }

    /// D430: the facts carry the event's time and, for a reply, its
    /// thread's root; the account's own receipts are told with the part of
    /// the room and the time of the event they name, and nobody else's are;
    /// a receipt for an event the account does not hold says nothing; and a
    /// deletion names its event as the notification did.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_inbox_hears_of_reading_and_deletions() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let threads = ThreadsActive::default();
        threads.set(true);
        let (client, mut rx) = account_from(
            &server,
            &ids,
            Some(lookups(HashMap::from([
                ("notifications.messages.enabled", json!(true)),
                ("notifications.details.content", json!("full")),
                ("notifications.details.images", json!(false)),
                ("notifications.details.show_account", json!(true)),
                ("notifications.messages.from_own_accounts", json!(false)),
                ("messages.threads.notify", json!("all")),
            ]))),
            synced(),
            Some(0),
            threads,
        )
        .await;
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(message("$root:hs.test", SENDER, "a root"))
                    .add_timeline_event(thread_reply("$reply:hs.test", "$root:hs.test", "a reply")),
            )
            .await;
        let root = ids.event(room(), event_id!("$root:hs.test"));
        let first = next(&mut rx).await.expect("the root is reported");
        assert_eq!((first.event, first.at, first.root), (root, 1_000, None));
        assert_eq!(first.in_thread, None);
        let reply = next(&mut rx).await.expect("the reply is reported");
        assert_eq!((reply.root, reply.in_thread), (Some(root), Some(root)));

        let receipts = EventFactory::new()
            .read_receipts()
            .add(
                event_id!("$unknown:hs.test"),
                user_id!("@example:localhost"),
                ReceiptType::Read,
                ReceiptThread::Unthreaded,
            )
            .add(
                event_id!("$root:hs.test"),
                user_id!("@carol:hs.test"),
                ReceiptType::Read,
                ReceiptThread::Main,
            )
            .add(
                event_id!("$root:hs.test"),
                user_id!("@example:localhost"),
                ReceiptType::ReadPrivate,
                ReceiptThread::Thread(event_id!("$root:hs.test").to_owned()),
            )
            .into_event();
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_receipt(receipts)
                    .add_timeline_event(
                        serde_json::from_value::<Raw<AnySyncTimelineEvent>>(json!({
                            "type": "m.room.redaction",
                            "event_id": "$gone:hs.test",
                            "sender": SENDER,
                            "origin_server_ts": 2_000,
                            "redacts": "$reply:hs.test",
                            "content": { "redacts": "$reply:hs.test" },
                        }))
                        .expect("a raw redaction"),
                    ),
            )
            .await;
        let mut heard = [
            next_reading(&mut rx).await.expect("one"),
            next_reading(&mut rx).await.expect("the other"),
        ];
        heard.sort_by_key(|event| matches!(event, AccountEvent::Deleted(_)));
        assert!(
            matches!(
                heard[0],
                AccountEvent::ReadUpTo { room: read, part: ReadPart::Thread(of), at: 1_000 }
                    if read == first.room && of == root
            ),
            "{heard:?}"
        );
        assert!(
            matches!(heard[1], AccountEvent::Deleted(event) if event == reply.event),
            "{heard:?}"
        );
        assert!(next_reading(&mut rx).await.is_none());
    }

    fn said(name: &str) -> Raw<AnySyncTimelineEvent> {
        message(&format!("${name}:hs.test"), SENDER, name)
    }

    /// A sync answer that holds `newest` of `room` alone, with what the push
    /// rules need to know of the user.
    fn whole(room: &RoomId, newest: &str) -> JoinedRoomBuilder {
        JoinedRoomBuilder::new(room)
            .add_state_event(member(OWN, "Me"))
            .add_timeline_event(said(newest))
    }

    /// One that also says that the server left out what came before it.
    fn cut_short(newest: &str) -> JoinedRoomBuilder {
        whole(room(), newest)
            .set_timeline_limited()
            .set_timeline_prev_batch(format!("before-{newest}"))
    }

    /// The server's answer to a request for older messages, newest first,
    /// with more before them.
    fn older(events: Vec<Raw<AnySyncTimelineEvent>>, end: &str) -> RoomMessagesResponseTemplate {
        let events: Vec<Raw<AnyTimelineEvent>> =
            events.into_iter().map(Raw::cast_unchecked).collect();
        RoomMessagesResponseTemplate::default()
            .events(events)
            .end_token(end)
    }

    /// The texts reported until a quiet while.
    async fn texts(rx: &mut mpsc::UnboundedReceiver<AccountEvent>) -> Vec<String> {
        let mut all = Vec::new();
        while let Some(facts) = next(rx).await {
            all.push(facts.body);
        }
        all
    }

    /// An account that has heard "beginning" of [`room`] and then "heard".
    async fn account_in_a_room(
        server: &MatrixMockServer,
        ids: &ProfileIds,
    ) -> (Client, mpsc::UnboundedReceiver<AccountEvent>) {
        let route = at_level("all");
        let (client, mut rx) = account(server, ids, Some(route), synced()).await;
        for heard in ["beginning", "heard"] {
            server.sync_room(&client, whole(room(), heard)).await;
            let facts = next(&mut rx).await.expect("it is reported");
            assert_eq!(facts.body, heard);
        }
        (client, rx)
    }

    /// D432 (B376): what a sync answer left out of a room is asked for and
    /// reported before its newest message, oldest first, those behind a
    /// message heard before too.
    #[tokio::test(flavor = "multi_thread")]
    async fn what_a_sync_answer_left_out_is_reported_before_the_newest() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        // The oldest is not known, so the core asks once more.
        let first = vec![said("third"), said("second"), said("heard"), said("first")];
        for (from, events, end) in [
            ("before-newest", first, "more"),
            ("more", vec![said("heard")], "start"),
        ] {
            server
                .mock_room_messages()
                .match_from(from)
                .match_limit(30)
                .ok(older(events, end))
                .expect(1)
                .mount()
                .await;
        }
        server.sync_room(&client, cut_short("newest")).await;
        assert_eq!(texts(&mut rx).await, ["first", "second", "third", "newest"]);
    }

    /// D432: a request that fails holds back nothing that was heard.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_failed_request_for_what_was_missed_holds_nothing_back() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        let refusal = json!({ "errcode": "M_FORBIDDEN", "error": "no" });
        server
            .mock_room_messages()
            .respond_with_code_and_json(403, refusal)
            .expect(1)
            .mount()
            .await;
        server.sync_room(&client, cut_short("newest")).await;
        assert_eq!(texts(&mut rx).await, ["newest"]);
    }

    /// D432: while the server takes its time over what one room missed, that
    /// room's newest message waits, and every other room's is reported.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_slow_answer_holds_back_its_own_room_alone() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        let slow = older(vec![said("missed"), said("heard")], "start");
        server
            .mock_room_messages()
            .with_delay(Duration::from_secs(2))
            .ok(slow)
            .expect(1)
            .mount()
            .await;
        server.sync_room(&client, cut_short("newest")).await;
        let other = room_id!("!other:hs.test");
        server.sync_room(&client, whole(other, "elsewhere")).await;
        assert_eq!(texts(&mut rx).await, ["elsewhere", "missed", "newest"]);
    }

    /// D432: of what was missed, a message without its key is heard of as
    /// the encrypted one it is; one that was deleted is not, and the deletion
    /// of one heard before is passed on.
    #[tokio::test(flavor = "multi_thread")]
    async fn what_was_missed_is_read_as_a_sync_brings_it() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        let raw = |value: Value| -> Raw<AnySyncTimelineEvent> {
            serde_json::from_value(value).expect("a raw event")
        };
        let secret = raw(json!({
            "type": "m.room.encrypted",
            "event_id": "$secret:hs.test",
            "sender": SENDER,
            "origin_server_ts": 1_000,
            "content": {
                "algorithm": "m.megolm.v1.aes-sha2",
                "ciphertext": "AwgAEnACgAkLmt6qF84IK++J7UDH2Za1YVchHyprqTqsg2yyOwAtHaZT",
                "device_id": "DEVICE",
                "sender_key": "tOdvW6CTv6hkQAPrPiRXLXJ7UDbwqSTz2GPQ0jHrnyQ",
                "session_id": "C6ko4Zy6vk5vEP9RAcVWgSKfJzWKhKJzKSgBtNvLHSM",
            },
        }));
        let gone = raw(json!({
            "type": "m.room.message",
            "event_id": "$gone:hs.test",
            "sender": SENDER,
            "origin_server_ts": 1_000,
            "content": {},
            "unsigned": { "redacted_because": {
                "type": "m.room.redaction",
                "event_id": "$why:hs.test",
                "sender": SENDER,
                "origin_server_ts": 1_000,
                "redacts": "$gone:hs.test",
                "content": { "redacts": "$gone:hs.test" },
            } },
        }));
        let deletion = raw(json!({
            "type": "m.room.redaction",
            "event_id": "$deletion:hs.test",
            "sender": SENDER,
            "origin_server_ts": 1_000,
            "redacts": "$heard:hs.test",
            "content": { "redacts": "$heard:hs.test" },
        }));
        // The default rules notify of an encrypted message in a room of two.
        server
            .mock_room_messages()
            .ok(older(vec![deletion, gone, secret, said("heard")], "start"))
            .expect(1)
            .mount()
            .await;
        let newest = cut_short("newest").add_state_event(member(SENDER, "Carol"));
        let newest = newest.set_joined_members_count(2);
        server.sync_room(&client, newest).await;
        let event = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await;
        let heard = ids.event(room(), event_id!("$heard:hs.test"));
        assert!(
            matches!(event, Ok(Some(AccountEvent::Deleted(event))) if event == heard),
            "{event:?}"
        );
        let missed = next(&mut rx).await.expect("the encrypted message");
        let secret = ids.event(room(), event_id!("$secret:hs.test"));
        assert_eq!((missed.event, missed.body.as_str()), (secret, ""));
        assert_eq!(texts(&mut rx).await, ["newest"]);
    }

    /// D1081: a deletion that a cut sync left out is heard of as one that a
    /// sync brings.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_missed_deletion_of_an_own_message_is_told() {
        let own = user_id!("@example:localhost");
        let newest = event_id!("$newest:hs.test");
        let read = EventFactory::new()
            .read_receipts()
            .add(newest, own, ReceiptType::Read, ReceiptThread::Unthreaded)
            .into_event();
        for part in [cut_short("newest"), cut_short("newest").add_receipt(read)] {
            a_missed_deletion(part).await;
        }
    }

    async fn a_missed_deletion(part: JoinedRoomBuilder) {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        let mine = JoinedRoomBuilder::new(room());
        let mine = mine.add_timeline_event(message("$mine:hs.test", "@example:localhost", "mine"));
        server.sync_room(&client, mine).await;
        let deletion = json!({
            "type": "m.room.redaction",
            "event_id": "$deletion:hs.test",
            "sender": SENDER,
            "origin_server_ts": 1_000,
            "redacts": "$mine:hs.test",
            "content": { "redacts": "$mine:hs.test", "reason": "Off topic" },
        });
        let deletion = serde_json::from_value(deletion).expect("a raw event");
        server
            .mock_room_messages()
            .ok(older(vec![deletion, said("heard")], "start"))
            .expect(1)
            .mount()
            .await;
        server.sync_room(&client, part).await;
        let told = async {
            loop {
                if let Some(AccountEvent::DeletedByOthers(list)) = rx.recv().await {
                    break list;
                }
            }
        };
        let told = tokio::time::timeout(Duration::from_secs(10), told).await;
        let list = told.expect("it is told");
        assert_eq!(list.len(), 1, "{list:?}");
        assert_eq!(list[0].event, ids.event(room(), event_id!("$mine:hs.test")));
    }

    /// D432: what the user has read by then, on another device, is not
    /// reported. A receipt that leaves the threads out covers no reply in
    /// one.
    #[tokio::test(flavor = "multi_thread")]
    async fn what_was_missed_and_read_elsewhere_is_not_reported() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        let reply = thread_reply("$reply:hs.test", "$heard:hs.test", "a reply");
        let missed = vec![said("unread"), said("read"), reply, said("older")];
        server
            .mock_room_messages()
            .ok(older(missed, "start"))
            .expect(1..)
            .mount()
            .await;
        let receipt = EventFactory::new()
            .read_receipts()
            .add(
                event_id!("$read:hs.test"),
                user_id!("@example:localhost"),
                ReceiptType::ReadPrivate,
                ReceiptThread::Main,
            )
            .into_event();
        let newest = cut_short("newest").add_receipt(receipt);
        server.sync_room(&client, newest).await;
        assert_eq!(texts(&mut rx).await, ["a reply", "unread", "newest"]);
    }

    /// D432: a receipt for the newest message covers all that was missed
    /// before it.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_receipt_for_the_newest_covers_what_was_missed() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        server
            .mock_room_messages()
            .ok(older(vec![said("missed"), said("heard")], "start"))
            .expect(1)
            .mount()
            .await;
        let receipt = EventFactory::new()
            .read_receipts()
            .add(
                event_id!("$newest:hs.test"),
                user_id!("@example:localhost"),
                ReceiptType::Read,
                ReceiptThread::Unthreaded,
            )
            .into_event();
        let newest = cut_short("newest").add_receipt(receipt);
        server.sync_room(&client, newest).await;
        assert_eq!(texts(&mut rx).await, ["newest"]);
    }

    /// D432: what lies before the first event the session heard of in a room,
    /// as before the user joined it, was not missed.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_rooms_history_is_not_reported_as_missed() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (client, mut rx) = account_in_a_room(&server, &ids).await;
        let events = ["missed", "heard", "beginning", "history"].map(said);
        server
            .mock_room_messages()
            .ok(older(events.to_vec(), "more"))
            .expect(1)
            .mount()
            .await;
        server.sync_room(&client, cut_short("newest")).await;
        assert_eq!(texts(&mut rx).await, ["missed", "newest"]);
    }

    /// NT-27 in the actor: nothing is asked before the session's first sync
    /// has completed, of a room that is older than the session, of one the
    /// session hears of for the first time, as after joining it, or of one
    /// that was not cut short.
    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_is_asked_where_nothing_was_missed() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let asked = server.mock_room_messages();
        let asked = asked.ok(older(vec![said("missed")], "start"));
        asked.never().mount().await;
        let silent = futures_util::stream::pending();
        let (client, mut rx) = account(&server, &ids, None, silent).await;
        server.sync_room(&client, whole(room(), "heard")).await;
        server.sync_room(&client, cut_short("newest")).await;
        assert_eq!(texts(&mut rx).await, Vec::<String>::new());

        let late = Some(1_000 + 300_001);
        let threads = ThreadsActive::default();
        let (client, mut rx) = account_from(&server, &ids, None, synced(), late, threads).await;
        server.sync_room(&client, whole(room(), "heard")).await;
        server.sync_room(&client, cut_short("newest")).await;
        assert_eq!(texts(&mut rx).await, Vec::<String>::new());

        let (client, mut rx) = account(&server, &ids, None, synced()).await;
        server.sync_room(&client, cut_short("newest")).await;
        assert_eq!(texts(&mut rx).await, ["newest"]);
        server.sync_room(&client, whole(room(), "after")).await;
        assert_eq!(texts(&mut rx).await, ["after"]);
    }

    /// NT-10: what the account's first sync of the session delivers is not
    /// reported, old or not; an event that arrives after the room list has
    /// reported a state that follows a completed sync is.
    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_from_the_first_sync_is_reported() {
        let server = Server::new().await;
        let ids = ProfileIds::default();
        let (states, heard) = mpsc::unbounded_channel();
        let stream = futures_util::stream::unfold(heard, async |mut heard| {
            heard.recv().await.map(|state| (state, heard))
        });
        let (client, mut rx) = account(&server, &ids, None, stream).await;
        states.send(ListState::Init).expect("the task listens");
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room())
                    .add_state_event(member(OWN, "Me"))
                    .add_timeline_event(message("$old:hs.test", SENDER, "from the backlog")),
            )
            .await;
        assert!(
            next(&mut rx).await.is_none(),
            "nothing before the first completed sync"
        );
        states.send(ListState::SettingUp).expect("the task listens");
        // The state goes through the task's channel before the next sync's
        // events, which need an exchange with the server first.
        tokio::time::sleep(Duration::from_millis(200)).await;
        server
            .sync_room(
                &client,
                JoinedRoomBuilder::new(room()).add_timeline_event(message(
                    "$new:hs.test",
                    SENDER,
                    "new",
                )),
            )
            .await;
        let facts = next(&mut rx).await.expect("reported once a sync completed");
        assert_eq!(facts.body, "new");
    }
}
