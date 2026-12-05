// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi-core::notify` from the shell
//! ([verification.md](../../../docs/verification.md#property-tests-in-the-shell)):
//! scenario tables written from the prose of accounts-and-crypto.md's
//! "Notifications and unread counts" and privacy-and-security.md's "OS
//! notifications", independently of the specs: muted accounts, own-account
//! senders, a shared event seen by two accounts, encrypted rooms under
//! each content level, thread replies and the badge total. NT-1 to NT-9.

use kyubi_core::layout::AcctRef;
use kyubi_core::notify::{
    AccountCounts, ContentLevel, EventFacts, Named, Notification, NotifyAnswer, NotifySettings,
    Shown, Silence, ThreadReply, badge_total, decide_notification,
};
use kyubi_core::thread_rules::{Subscription, ThreadNotify};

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
        event: 7,
        sender: 500,
        encrypted: false,
        push_notify: true,
        push_highlight: false,
        thread: None,
        sender_name: SENDER,
        body: BODY,
    }
}

/// The defaults of configuration.md: enabled, `generic`, no images, the
/// account label shown, nothing from own accounts.
fn defaults() -> NotifySettings {
    NotifySettings {
        enabled: true,
        content: ContentLevel::Generic,
        images: false,
        show_account: true,
        from_own_accounts: false,
        muted: false,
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
            for muted in BOOLS {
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
                                muted,
                                do_not_disturb,
                                from_own_accounts,
                                ..defaults()
                            };
                            // "Each account has its own mute and
                            // do-not-disturb"; "Events sent by another local
                            // account's user ID do not notify by default".
                            let own_sender = OWN.contains(&sender);
                            let expected = push_notify
                                && enabled
                                && !muted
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
    let muted = NotifySettings {
        muted: true,
        ..defaults()
    };
    assert_eq!(silent(event(), muted), Silence::Muted);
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
            let s = NotifySettings {
                content,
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
        event: 8,
        ..event()
    };
    let n = shown(decide_notification(&other, first_settings, &OWN, &already));
    assert_eq!(n.accounts.len(), 1);
}

#[test]
fn nt4_a_muted_account_is_not_merged_in() {
    let first = shown(decide_notification(&event(), defaults(), &OWN, &[]));
    let already = [first.record];
    let second_event = EventFacts {
        account: AcctRef::new(2),
        room: 20,
        ..event()
    };
    let muted = NotifySettings {
        muted: true,
        ..defaults()
    };
    let answer = decide_notification(&second_event, muted, &OWN, &already);
    assert!(matches!(answer, NotifyAnswer::Silent(Silence::Muted)));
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
