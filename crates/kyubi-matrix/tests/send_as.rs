// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's send-as check (`kyubi_matrix::account::send_as`)
//! against matrix-sdk's `MatrixMockServer`: what the actor reads of a
//! command, its account's membership and `writing.composer.confirm_send`, and what
//! the core's `send_check` answers (SA-4 to SA-6). The actor's send
//! functions take the `SendPermit` by value, so a command the check does
//! not permit has no way to the SDK. Also what a permitted text goes out as
//! under the room's `writing.composer.markdown` (D180). Every identifier is synthetic.

use std::collections::HashMap;

use kyubi_matrix::account::actor::SendError;
use kyubi_matrix::account::mentions::{DraftText, ReadAs, SentAs};
use kyubi_matrix::account::room_settings::{LookupFor, RoomSettingsLookups};
use kyubi_matrix::account::rows::{Keys, RoomKey};
use kyubi_matrix::account::send_as::{Asked, Confirms, SendAs, SendChecks, SendRefusal, Target};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContentWithoutRelation;
use matrix_sdk::ruma::room_id;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder};
use serde_json::{Value, json};

/// A client that has joined one room and is invited to another.
struct Rooms {
    _server: MatrixMockServer,
    client: Client,
    keys: Keys,
    joined: RoomKey,
    invited: RoomKey,
}

async fn rooms() -> Rooms {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let joined = room_id!("!joined:hs.test");
    let invited = room_id!("!invited:hs.test");
    server
        .sync_room(&client, JoinedRoomBuilder::new(joined))
        .await;
    server
        .sync_room(&client, InvitedRoomBuilder::new(invited))
        .await;
    let keys = Keys::default();
    Rooms {
        joined: keys.room(joined),
        invited: keys.room(invited),
        _server: server,
        client,
        keys,
    }
}

/// A settings route that answers `writing.composer.confirm_send` with `value`, or
/// nothing when it is `None`.
fn confirm_send(value: Option<&str>) -> RoomSettingsLookups {
    settings("writing.composer.confirm_send", value.map(|v| json!(v)))
}

/// A settings route that answers `key` with `value`, or nothing when it is
/// `None`, and every other setting with nothing.
fn settings(key: &str, value: Option<Value>) -> RoomSettingsLookups {
    let values: HashMap<String, Value> = value.map(|v| (key.to_owned(), v)).into_iter().collect();
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer = lookup.keys.iter().map(|k| values.get(k).cloned()).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    route
}

fn confirmed(acct: AcctId, by: AcctId) -> SendAs {
    SendAs {
        acct,
        confirmed_for: Some(by),
    }
}

/// A command naming another account, a room the account has not joined,
/// or a relation whose target row is of another account or room is
/// refused (SA-4, SA-5). One naming the actor's own account in a joined
/// room is permitted, for that room.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_actors_own_account_in_a_joined_room_is_permitted() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let other = AcctId::new_random();
    let mut checks = SendChecks::new(own, None);

    let not_own = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(other),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(
        not_own,
        Err(SendError::Refused(SendRefusal::NotOwnAccount))
    ));
    let not_joined = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.invited,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(
        not_joined,
        Err(SendError::Refused(SendRefusal::NotJoined))
    ));
    for target in [
        Target {
            acct: other,
            room: r.joined,
        },
        Target {
            acct: own,
            room: r.invited,
        },
    ] {
        let crossed = checks
            .check(
                &r.client,
                &r.keys,
                SendAs::new(own),
                r.joined,
                LookupFor::Room,
                Some(target),
            )
            .await;
        assert!(matches!(
            crossed,
            Err(SendError::Refused(SendRefusal::CrossContext))
        ));
    }
    let same = Target {
        acct: own,
        room: r.joined,
    };
    let permit = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.joined,
            LookupFor::Room,
            Some(same),
        )
        .await
        .expect("a permit");
    assert_eq!(permit.room(), r.joined.0);
}

/// `always` asks before every send unless the command carries the user's
/// confirmation for its own account; a confirmation that names another
/// account counts for nothing, and a refusal comes before any question
/// (SA-6).
#[tokio::test(flavor = "multi_thread")]
async fn always_asks_before_every_send() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let other = AcctId::new_random();
    let mut checks = SendChecks::new(own, Some(confirm_send(Some("always"))));
    for _ in 0..2 {
        let asked = checks
            .check(
                &r.client,
                &r.keys,
                SendAs::new(own),
                r.joined,
                LookupFor::Room,
                None,
            )
            .await;
        assert!(matches!(asked, Err(SendError::ConfirmSend)));
        let permitted = checks
            .check(
                &r.client,
                &r.keys,
                confirmed(own, own),
                r.joined,
                LookupFor::Room,
                None,
            )
            .await;
        assert!(permitted.is_ok(), "{:?}", permitted.err());
    }
    let wrong = checks
        .check(
            &r.client,
            &r.keys,
            confirmed(own, other),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(wrong, Err(SendError::ConfirmSend)));
    let refused = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(other),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(
        refused,
        Err(SendError::Refused(SendRefusal::NotOwnAccount))
    ));
}

/// `first-in-session` asks until the session's first confirmed send, and
/// never after it (SA-6).
#[tokio::test(flavor = "multi_thread")]
async fn first_in_session_asks_once() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let mut checks = SendChecks::new(own, Some(confirm_send(Some("first-in-session"))));
    let asked = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(asked, Err(SendError::ConfirmSend)));
    let first = checks
        .check(
            &r.client,
            &r.keys,
            confirmed(own, own),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(first.is_ok(), "{:?}", first.err());
    let later = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(later.is_ok(), "{:?}", later.err());
}

/// The answer to a deletion's question confirms the deletion alone: the
/// session's first message still asks (D250).
#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_deletion_confirms_no_send() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let mut checks = SendChecks::new(own, Some(confirm_send(Some("first-in-session"))));
    for (command, permitted) in [(SendAs::new(own), false), (confirmed(own, own), true)] {
        let answer = checks
            .check_for(
                Asked {
                    scope: Confirms::Itself,
                    target: LookupFor::Room,
                },
                &r.client,
                &r.keys,
                command,
                r.joined,
                None,
            )
            .await;
        assert_eq!(answer.is_ok(), permitted);
    }
    let message = checks
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(message, Err(SendError::ConfirmSend)));
}

/// A settings route that cannot resolve `writing.composer.confirm_send` refuses
/// the send; an actor with no route at all has no settings store, so the
/// setting is its default, `never`.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_setting_refuses_and_no_store_means_never() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let mut unread = SendChecks::new(own, Some(confirm_send(None)));
    let refused = unread
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(matches!(refused, Err(SendError::SettingUnread)));
    let mut none = SendChecks::new(own, None);
    let permitted = none
        .check(
            &r.client,
            &r.keys,
            SendAs::new(own),
            r.joined,
            LookupFor::Room,
            None,
        )
        .await;
    assert!(permitted.is_ok(), "{:?}", permitted.err());
}

/// The content `text` goes out as in the joined room.
async fn content(
    checks: &SendChecks,
    r: &Rooms,
    text: impl Into<DraftText>,
) -> Result<Value, SendError> {
    let message = checks
        .outgoing(&r.client, &r.keys, r.joined, LookupFor::Room, &text.into())
        .await?;
    let message = RoomMessageEventContentWithoutRelation::from(message);
    Ok(serde_json::to_value(message).expect("a content serializes"))
}

/// `writing.composer.markdown` decides, for the room, whether a message is read as
/// Markdown or goes out as typed (D180). An actor with no settings store
/// takes the default, on. The content names nothing but the text.
#[tokio::test(flavor = "multi_thread")]
async fn markdown_follows_the_rooms_setting() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let text = "**hi** ||there||\n-# small";
    let formatted = json!({
        "msgtype": "m.text",
        "body": "hi [Spoiler]\nsmall",
        "format": "org.matrix.custom.html",
        "formatted_body": "<p><strong>hi</strong> <span data-mx-spoiler>there</span></p>\
                           <p><sub>small</sub></p>",
        "m.mentions": {},
    });
    let on = SendChecks::new(
        own,
        Some(settings("writing.composer.markdown", Some(json!(true)))),
    );
    let default = SendChecks::new(own, None);
    for checks in [on, default] {
        assert_eq!(content(&checks, &r, text).await.expect("sent"), formatted);
    }
    let off = SendChecks::new(
        own,
        Some(settings("writing.composer.markdown", Some(json!(false)))),
    );
    assert_eq!(
        content(&off, &r, text).await.expect("sent"),
        json!({ "msgtype": "m.text", "body": text, "m.mentions": {} }),
    );
}

/// A room whose `writing.composer.markdown` cannot be read, or that the account does
/// not know, sends nothing: a message meant to hide text never goes out with
/// it in plain sight because a lookup failed. One too long to go out with
/// its spoilers hidden is refused too.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_that_cannot_go_out_as_meant_is_refused() {
    let r = rooms().await;
    let own = AcctId::new_random();
    for value in [None, Some(json!("yes"))] {
        let unread = SendChecks::new(own, Some(settings("writing.composer.markdown", value)));
        assert!(matches!(
            content(&unread, &r, "hello").await,
            Err(SendError::MarkdownUnread)
        ));
    }
    let on = SendChecks::new(
        own,
        Some(settings("writing.composer.markdown", Some(json!(true)))),
    );
    let unknown = on
        .outgoing(
            &r.client,
            &r.keys,
            RoomKey(999),
            LookupFor::Room,
            &"hello".into(),
        )
        .await;
    assert!(matches!(unknown, Err(SendError::MarkdownUnread)));
    let long = format!("||a|| {}", "word ".repeat(20_000));
    assert!(matches!(
        content(&on, &r, long.as_str()).await,
        Err(SendError::SpoilerTooLong(_))
    ));
}

/// A slash command in a message's place (D461) chooses the message's kind
/// and how it is read, whatever the room's setting says; what it says of
/// neither, the setting decides. Nothing in the content tells which command
/// it was.
#[tokio::test(flavor = "multi_thread")]
async fn a_command_chooses_the_kind_and_the_reading() {
    let r = rooms().await;
    let own = AcctId::new_random();
    let [on, off] = [true, false].map(|value| {
        SendChecks::new(
            own,
            Some(settings("writing.composer.markdown", Some(json!(value)))),
        )
    });
    let text = "*hi*";
    let sent = async |checks: &SendChecks, sent_as: SentAs, read_as: ReadAs| {
        let draft = DraftText {
            sent_as,
            read_as,
            ..text.into()
        };
        content(checks, &r, draft).await.expect("sent")
    };
    let plain = |kind: &str| json!({ "msgtype": kind, "body": text, "m.mentions": {} });
    let read = |kind: &str| {
        json!({
            "msgtype": kind,
            "body": text,
            "format": "org.matrix.custom.html",
            "formatted_body": "<em>hi</em>",
            "m.mentions": {},
        })
    };
    let setting = ReadAs::Setting;
    assert_eq!(
        sent(&on, SentAs::Emote, setting.clone()).await,
        read("m.emote")
    );
    assert_eq!(
        sent(&off, SentAs::Emote, setting.clone()).await,
        plain("m.emote")
    );
    assert_eq!(sent(&on, SentAs::Notice, setting).await, read("m.notice"));
    let (typed, markdown) = (ReadAs::Typed, ReadAs::Markdown);
    assert_eq!(sent(&on, SentAs::Text, typed).await, plain("m.text"));
    assert_eq!(sent(&off, SentAs::Text, markdown).await, read("m.text"));
    let reason = "greeting".to_owned();
    assert_eq!(
        sent(&on, SentAs::Text, ReadAs::Hidden { reason }).await,
        json!({
            "msgtype": "m.text",
            "body": "[Spoiler for greeting]",
            "format": "org.matrix.custom.html",
            "formatted_body": "<span data-mx-spoiler=\"greeting\">*hi*</span>",
            "m.mentions": {},
        })
    );
}
