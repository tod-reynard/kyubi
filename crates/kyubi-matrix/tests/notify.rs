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
//! apply and the posted text.

use kyubi_core::layout::AcctRef;
use kyubi_core::notify::{
    AccountCounts, ContentLevel, EventFacts, FlaggedAs, ListState, Named, Notification,
    NotifyAnswer, NotifyReads, NotifySession, NotifySettings, Passed, Read, RoomEncryption, Shown,
    Silence, ThreadReply, badge_total, counts_as_encrypted, decide_notification, posted_text,
    settings_as_read, thread_rules_apply,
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
                    let mut session = NotifySession::start();
                    let mut synced = false;
                    for passed in run {
                        let stepped = session.step(passed);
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
    let first = NotifySession::start().step(Passed::State(ListState::Init));
    let backlog = first.session.step(Passed::Flagged(FlaggedAs::Sync));
    assert!(!backlog.reports);
    let done = backlog.session.step(Passed::State(ListState::SettingUp));
    assert!(done.session.step(Passed::Flagged(FlaggedAs::Sync)).reports);
}

/// NT-11: a room counts as encrypted unless it is known not to be, so the
/// notification of a room whose state is unknown carries no message text
/// at any level ("no content for encrypted rooms").
#[test]
fn nt11_a_room_of_unknown_encryption_counts_as_encrypted() {
    assert!(counts_as_encrypted(RoomEncryption::Encrypted));
    assert!(counts_as_encrypted(RoomEncryption::Unknown));
    assert!(!counts_as_encrypted(RoomEncryption::NotEncrypted));
    for level in LEVELS {
        let ev = EventFacts {
            encrypted: counts_as_encrypted(RoomEncryption::Unknown),
            ..event()
        };
        let s = NotifySettings {
            content: level,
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
    }
}

/// NT-12: with nothing to read the settings are configuration.md's
/// defaults and `subscribed`; a value read is used as read; the account's
/// own switches pass through; and one failed read, whichever, gives
/// nothing.
#[test]
fn nt12_an_unread_setting_reports_nothing_and_an_absent_one_takes_its_default() {
    let read = settings_as_read(absent(), false, false).expect("the defaults");
    assert_eq!(read.settings, defaults());
    assert_eq!(read.threads_notify, ThreadNotify::Subscribed);
    for muted in BOOLS {
        for do_not_disturb in BOOLS {
            let read = settings_as_read(absent(), muted, do_not_disturb).expect("the defaults");
            assert_eq!(
                (read.settings.muted, read.settings.do_not_disturb),
                (muted, do_not_disturb)
            );
        }
    }
    let all = NotifyReads {
        enabled: Read::Value(false),
        content: Read::Value(ContentLevel::Full),
        images: Read::Value(true),
        show_account: Read::Value(false),
        from_own_accounts: Read::Value(true),
        threads_notify: Read::Value(ThreadNotify::Mentions),
    };
    let read = settings_as_read(all, false, false).expect("every setting read");
    assert_eq!(
        read.settings,
        NotifySettings {
            enabled: false,
            content: ContentLevel::Full,
            images: true,
            show_account: false,
            from_own_accounts: true,
            muted: false,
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
        assert!(
            settings_as_read(reads, false, false).is_none(),
            "setting {failed}"
        );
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

/// NT-15: the title is the labels of the accounts named with their label,
/// in the order named and separated by a comma and a space; the body is
/// the text, behind the sender and a colon when the sender is named.
#[test]
fn nt15_the_posted_text_holds_what_the_notification_names() {
    let label = |n: u32| Some(format!("Account {n}"));
    let first = shown(decide_notification(&event(), defaults(), &OWN, &[]));
    let record = first.record;
    let posted = posted_text(&first, &[label(1)]);
    assert_eq!(posted.title, "Account 1");
    assert_eq!(posted.body, "New message", "`generic` names no sender");
    let full = NotifySettings {
        content: ContentLevel::Full,
        ..defaults()
    };
    let alone = shown(decide_notification(&event(), full, &OWN, &[]));
    assert_eq!(
        posted_text(&alone, &[label(1)]).body,
        format!("{SENDER}: {BODY}")
    );
    let sender = NotifySettings {
        content: ContentLevel::Sender,
        ..defaults()
    };
    let named = shown(decide_notification(&event(), sender, &OWN, &[]));
    assert_eq!(
        posted_text(&named, &[label(1)]).body,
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
        posted_text(&both, &[label(1), label(2)]).title,
        "Account 1, Account 2"
    );
    // An account the window has no label for is left out, and so is one
    // whose context hides its label.
    assert_eq!(posted_text(&both, &[None, label(2)]).title, "Account 2");
    assert_eq!(posted_text(&both, &[label(1)]).title, "Account 1");
    assert_eq!(posted_text(&both, &[]).title, "");
    let hidden = NotifySettings {
        show_account: false,
        ..full
    };
    let both = merged(decide_notification(&second, hidden, &OWN, &[record]));
    assert_eq!(posted_text(&both, &[label(1), label(2)]).title, "Account 1");
}

// ---- The account actor's facts (`kyubi_matrix::account::notify`), T0 ----

/// Mock-server tests of the facts the actor reports for an event the push
/// rules flag (D62). Every identifier is synthetic.
mod facts {
    use std::collections::HashMap;
    use std::time::Duration;

    use futures_util::{Stream, StreamExt as _};
    use kyubi_core::layout::AcctRef;
    use kyubi_core::notify::{
        ContentLevel, EventFacts, ListState, NotifyAnswer, Silence, decide_notification,
    };
    use kyubi_matrix::account::actor::AccountEvent;
    use kyubi_matrix::account::notify::{NotifyFacts, ProfileIds, ThreadsActive, Watch, watch};
    use kyubi_matrix::account::room_settings::RoomSettingsLookups;
    use kyubi_matrix::account::rows::Keys;
    use kyubi_matrix::storage::AcctId;
    use matrix_sdk::Client;
    use matrix_sdk::ruma::events::{AnySyncStateEvent, AnySyncTimelineEvent};
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{RoomId, room_id, user_id};
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk_test::JoinedRoomBuilder;
    use serde_json::{Value, json};
    use tokio::sync::mpsc;

    const SENDER: &str = "@carol:hs.test";
    /// The mock client's own user, `MockClientBuilder`'s default.
    const OWN: &str = "@example:localhost";

    fn room() -> &'static RoomId {
        room_id!("!notify:hs.test")
    }

    fn message(id: &str, sender: &str, body: &str) -> Raw<AnySyncTimelineEvent> {
        serde_json::from_value(json!({
            "type": "m.room.message",
            "event_id": id,
            "sender": sender,
            "origin_server_ts": 1_000,
            "content": { "msgtype": "m.text", "body": body },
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
    /// for a key it does not hold.
    fn lookups(values: HashMap<&'static str, Value>) -> RoomSettingsLookups {
        let (route, mut asked) = RoomSettingsLookups::channel();
        tokio::spawn(async move {
            while let Some(lookup) = asked.recv().await {
                let answer = lookup
                    .keys
                    .iter()
                    .map(|k| values.get(k.as_str()).cloned())
                    .collect();
                let _answered = lookup.reply.send(answer);
            }
        });
        route
    }

    /// The states of a room list whose first sync has completed, and
    /// that reports nothing more.
    fn synced() -> impl Stream<Item = ListState> + Send + 'static {
        futures_util::stream::iter([ListState::SettingUp]).chain(futures_util::stream::pending())
    }

    /// An account on `server` whose notification task runs with `ids`,
    /// `route` and the room list's `states`, and the events it reports.
    async fn account(
        server: &MatrixMockServer,
        ids: &ProfileIds,
        route: Option<RoomSettingsLookups>,
        states: impl Stream<Item = ListState> + Send + 'static,
    ) -> (Client, mpsc::UnboundedReceiver<AccountEvent>) {
        let client = server.client_builder().build().await;
        let (events, rx) = mpsc::unbounded_channel();
        let task = watch(
            Watch {
                acct: AcctId::new_random(),
                client: client.clone(),
                keys: Keys::default(),
                ids: ids.clone(),
                lookups: route,
                threads: ThreadsActive::default(),
                events,
            },
            states,
        )
        .await;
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

    /// A message the default push rules flag is reported, with the
    /// sender's display name, the text, the room's encryption and the
    /// registered defaults where no settings route exists.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_flagged_message_is_reported_as_plain_facts() {
        let server = MatrixMockServer::new().await;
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

    /// The settings come from the room-scope route; a setting the route
    /// cannot read reports nothing, so no notification shows more than
    /// the settings allow.
    #[tokio::test(flavor = "multi_thread")]
    async fn settings_come_from_the_route_and_an_unread_one_reports_nothing() {
        let server = MatrixMockServer::new().await;
        let ids = ProfileIds::default();
        let full = HashMap::from([
            ("notifications.enabled", json!(true)),
            ("notifications.content", json!("full")),
            ("notifications.images", json!(false)),
            ("notifications.show_account", json!(false)),
            ("notifications.from_own_accounts", json!(true)),
            ("notifications.muted", json!(false)),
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

        let server = MatrixMockServer::new().await;
        let unread = HashMap::from([("notifications.enabled", json!(true))]);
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

    /// D66: an account whose `notifications.muted` resolves `true` reports
    /// its facts muted, and the core posts nothing for them (NT-1); one
    /// whose mute cannot be read reports nothing at all.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_muted_account_posts_nothing() {
        let settings = |muted: Option<Value>| {
            let mut values = HashMap::from([
                ("notifications.enabled", json!(true)),
                ("notifications.content", json!("full")),
                ("notifications.images", json!(false)),
                ("notifications.show_account", json!(true)),
                ("notifications.from_own_accounts", json!(false)),
            ]);
            if let Some(muted) = muted {
                values.insert("notifications.muted", muted);
            }
            values
        };
        let ids = ProfileIds::default();
        for (muted, reported) in [
            (Some(json!(false)), Some(false)),
            (Some(json!(true)), Some(true)),
            (Some(json!("yes")), None),
            (None, None),
        ] {
            let server = MatrixMockServer::new().await;
            let route = Some(lookups(settings(muted.clone())));
            let (client, mut rx) = account(&server, &ids, route, synced()).await;
            server
                .sync_room(
                    &client,
                    JoinedRoomBuilder::new(room())
                        .add_state_event(member(OWN, "Me"))
                        .add_timeline_event(message("$muted:hs.test", SENDER, "hush")),
                )
                .await;
            let facts = next(&mut rx).await;
            assert_eq!(
                facts.as_ref().map(|f| f.settings.muted),
                reported,
                "with notifications.muted = {muted:?}"
            );
            let Some(facts) = facts else { continue };
            let event = EventFacts {
                account: AcctRef::new(1),
                room: facts.room.0,
                event: facts.event,
                sender: facts.sender,
                encrypted: facts.encrypted,
                push_notify: facts.push_notify,
                push_highlight: facts.push_highlight,
                thread: facts.thread,
                sender_name: &facts.sender_name,
                body: &facts.body,
            };
            let answer = decide_notification(&event, facts.settings, &facts.own, &[]);
            assert_eq!(
                matches!(answer, NotifyAnswer::Silent(Silence::Muted)),
                facts.settings.muted,
                "a muted account's event is silent, another's is not"
            );
        }
    }

    /// Two accounts of one profile name one event and one sender by the
    /// same numbers (NT-3 and NT-4 compare them); another profile numbers
    /// its own.
    #[tokio::test(flavor = "multi_thread")]
    async fn one_profile_names_an_event_once_for_every_account() {
        let first = MatrixMockServer::new().await;
        let second = MatrixMockServer::new().await;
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

    /// NT-10: what the account's first sync of the session delivers is not
    /// reported, old or not; an event that arrives after the room list has
    /// reported a state that follows a completed sync is.
    #[tokio::test(flavor = "multi_thread")]
    async fn nothing_from_the_first_sync_is_reported() {
        let server = MatrixMockServer::new().await;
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
