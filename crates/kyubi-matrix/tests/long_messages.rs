// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of long messages (`kyubi_matrix::account::long_messages`, D670)
//! against matrix-sdk's `MatrixMockServer`: a started actor is given drafts
//! as the composer gives them, and the tests read what it answers and what
//! reaches the homeserver, as a message or as a file. Every identifier is
//! synthetic.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use kyubi_core::attachment::NameMode;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options, SendError};
use kyubi_matrix::account::attachments::{
    self, Attachment, AttachmentSend, Reviewed, ReviewedFile,
};
use kyubi_matrix::account::broadcast::{BroadcastCommand, BroadcastError, BroadcastSend, KEEP_OUT};
use kyubi_matrix::account::edits::{Change, ChangeMessage, Place};
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::long_messages::{
    AsFile, CHARACTERS, FILE_TYPE, Goes, LINES, LongMessage, Loses, SEND_AS_FILE, TooLarge,
    fits_every,
};
use kyubi_matrix::account::mentions::{DraftMention, DraftText, MentionTo, ReadAs, SentAs};
use kyubi_matrix::account::read_only::READ_ONLY;
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{RowContent, RowKey};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadError};
use kyubi_media::{Prepared, TextType};
use matrix_sdk::ruma::{UInt, event_id, mxc_uri};
use matrix_sdk::test_utils::mocks::RoomRelationsResponseTemplate;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM, STEP, Syncs, create};

/// The path of a file on its way to the homeserver.
const UPLOAD: &str = "/_matrix/media/v3/upload";

/// The four settings as they are registered, but for the mode.
fn mode(mode: &str) -> Vec<(&'static str, Value)> {
    vec![
        (SEND_AS_FILE, json!(mode)),
        (CHARACTERS, json!(4000)),
        (LINES, json!(100)),
        (FILE_TYPE, json!("markdown")),
    ]
}

/// A settings route that answers with `values`, and every other setting with
/// what it takes to send without a question.
fn settings(values: Vec<(&'static str, Value)>) -> RoomSettingsLookups {
    let mut known: HashMap<&str, Value> = HashMap::from([
        ("writing.composer.markdown", json!(true)),
        ("writing.composer.confirm_send", json!("never")),
        (READ_ONLY, json!(false)),
        (KEEP_OUT, json!(false)),
        (attachments::STRIP, json!(true)),
        (attachments::ORIGINAL_QUALITY, json!(false)),
        (attachments::FILENAME_MODE, json!("neutral")),
        (attachments::UNSTRIPPABLE, json!("ask")),
        (attachments::REVIEW, json!("always")),
        (attachments::MAX_DIMENSION, json!(2048)),
        (attachments::JPEG_QUALITY, json!(85)),
    ]);
    known.extend(values);
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let answer = |key: &String| known.get(key.as_str()).cloned();
            let _answered = lookup.reply.send(lookup.keys.iter().map(answer).collect());
        }
    });
    route
}

/// A message of the room before the test, by Carol or by the account.
fn earlier(id: &str, sender: &str, body: &str) -> Value {
    json!({
        "type": "m.room.message",
        "event_id": id,
        "room_id": ROOM,
        "sender": sender,
        "origin_server_ts": 1_000,
        "content": { "msgtype": "m.text", "body": body },
    })
}

/// An actor in an open room of Carol's message and one of its own, under
/// `values`.
async fn start(name: &str, values: Vec<(&'static str, Value)>) -> Account {
    start_in(name, values, false).await
}

/// The same, in a room that is `encrypted` or known not to be.
async fn start_in(name: &str, values: Vec<(&'static str, Value)>, encrypted: bool) -> Account {
    let mut state = vec![create()];
    if encrypted {
        state.push(json!({
            "type": "m.room.encryption",
            "state_key": "",
            "event_id": "$encryption:hs.test",
            "sender": "@carol:hs.test",
            "origin_server_ts": 0,
            "content": { "algorithm": "m.megolm.v1.aes-sha2" },
        }));
    }
    let first = json!({
        "pos": "1",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": {
            ROOM: {
                "name": "Notes",
                "initial": true,
                "required_state": state,
                "timeline": [
                    earlier("$hers:hs.test", "@carol:hs.test", "hers"),
                    earlier("$own:hs.test", "@alice:hs.test", "own"),
                ],
            }
        },
    });
    let syncs = Syncs {
        first: Mutex::new(Some(first)),
    };
    let options = Options {
        room_settings: Some(settings(values)),
        ..Options::default()
    };
    let mut account = Account::start_over(name, syncs, options, async |_| {}).await;
    let server = &account.server;
    let encryption = server.mock_room_state_encryption().ignore_access_token();
    if encrypted {
        encryption.encrypted().mount().await;
    } else {
        encryption.plain().mount().await;
    }
    server
        .mock_room_relations()
        .ignore_access_token()
        .ok(RoomRelationsResponseTemplate::default())
        .mount()
        .await;
    server
        .mock_authenticated_media_config()
        .ignore_access_token()
        .ok(UInt::MAX)
        .mount()
        .await;
    // An address of its own for each upload, as every homeserver gives.
    for address in [
        mxc_uri!("mxc://hs.test/a"),
        mxc_uri!("mxc://hs.test/b"),
        mxc_uri!("mxc://hs.test/c"),
        mxc_uri!("mxc://hs.test/d"),
    ] {
        let upload = server.mock_upload().ignore_access_token().ok(address);
        upload.up_to_n_times(1).mount().await;
    }
    server
        .mock_room_send()
        .ignore_access_token()
        .ok(event_id!("$sent:hs.test"))
        .mount()
        .await;
    account.open(TimelineClaims::none()).await;
    account.settle().await;
    account
}

/// The row that shows `text`.
fn row(account: &Account, text: &str) -> RowKey {
    let shows =
        |content: &RowContent| matches!(content, RowContent::Message { body, .. } if body == text);
    account
        .rows
        .iter()
        .find(|row| shows(&row.content))
        .expect("the row")
        .key
}

/// Sends `body` as the room's composer does.
async fn send(account: &mut Account, body: DraftText) -> Result<(), SendError> {
    let (done, sent) = oneshot::channel();
    account.command(Command::SendText {
        send_as: SendAs::new(account.handle.acct()),
        room: account.room,
        body,
        done,
    });
    account.answer(sent).await
}

/// Sends `body` as a reply to Carol's message, which notifies her.
async fn reply(account: &mut Account, body: DraftText) -> Result<(), SendError> {
    reply_as(account, body, true).await
}

/// The same, as the bell says: `notify`.
async fn reply_as(account: &mut Account, body: DraftText, notify: bool) -> Result<(), SendError> {
    let (done, sent) = oneshot::channel();
    let (acct, room) = (account.handle.acct(), account.room);
    account.command(Command::SendReply {
        send_as: SendAs::new(acct),
        target: Target { acct, room },
        room,
        thread: None,
        row: row(account, "hers"),
        body,
        notify,
        confirmed: false,
        done,
    });
    account.answer(sent).await
}

/// The contents of the first `n` messages the homeserver got, once it has
/// them.
async fn sent(account: &Account, n: usize) -> Vec<Value> {
    tokio::time::timeout(STEP, async {
        loop {
            let sent = bodies(account, "/send/m.room.message/").await;
            if sent.len() >= n {
                return sent
                    .iter()
                    .map(|body| serde_json::from_slice(body).expect("JSON"))
                    .collect();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the messages reach the homeserver")
}

/// What the homeserver got at the paths that hold `part`.
async fn bodies(account: &Account, part: &str) -> Vec<Vec<u8>> {
    let requests = account.server.server().received_requests().await;
    requests
        .unwrap_or_default()
        .into_iter()
        .filter(|r| r.url.path().contains(part) && !r.body.is_empty())
        .map(|r| r.body)
        .collect()
}

/// The question about `text`, which can go as a message or cannot.
fn asks(text: &str, message: bool, loses: Option<Loses>) -> LongMessage {
    LongMessage {
        characters: u64::try_from(text.chars().count()).expect("a count"),
        lines: u64::try_from(text.split('\n').count()).expect("a count"),
        message,
        loses,
    }
}

fn goes(text: &str, goes: Goes) -> DraftText {
    DraftText {
        goes,
        ..DraftText::from(text)
    }
}

/// Lines enough to be long, and few enough characters for any message.
fn many_lines() -> String {
    format!("# Notes\n{}", "a *line*\n".repeat(120))
}

/// Too long for one message, in one line.
fn past_the_limit() -> String {
    "word ".repeat(16_000)
}

/// Under `ask` a long message is not sent until the user said how. As a file
/// it is the draft, byte for byte, as `message.md`, with its first line as
/// the caption; as a message it goes as every message does. A short one is
/// sent at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_message_asks_and_goes_as_the_user_says() {
    let mut account = start("long-ask", mode("ask")).await;
    let text = many_lines();
    let asked = send(&mut account, text.as_str().into()).await;
    let expected = asks(&text, true, None);
    assert!(
        matches!(asked, Err(SendError::Long(found)) if found == expected),
        "{asked:?}"
    );
    send(&mut account, "short".into()).await.expect("queued");
    let first = sent(&account, 1).await;
    assert_eq!(first[0]["body"], "short", "nothing went before the answer");
    assert_eq!(bodies(&account, UPLOAD).await, Vec::<Vec<u8>>::new());

    let file = goes(&text, Goes::File(Box::default()));
    send(&mut account, file).await.expect("queued");
    let all = sent(&account, 2).await;
    let event = &all[1];
    assert_eq!(event["msgtype"], "m.file");
    assert_eq!(event["filename"], "message.md");
    assert_eq!(event["body"], "Notes");
    assert_eq!(event["info"]["mimetype"], "text/markdown");
    assert_eq!(event["m.mentions"], json!({}));
    assert_eq!(bodies(&account, UPLOAD).await, [text.as_bytes()]);

    send(&mut account, goes(&text, Goes::Message))
        .await
        .expect("queued");
    let all = sent(&account, 3).await;
    assert_eq!(all[2]["msgtype"], "m.text");
    account.stop().await;
}

/// Under `automatic` a long message goes as a file without a question, but
/// for one that says or hides something a file cannot, which asks.
#[tokio::test(flavor = "multi_thread")]
async fn automatic_asks_only_where_something_would_be_lost() {
    let mut account = start("long-automatic", mode("automatic")).await;
    let text = many_lines();
    for (draft, loses) in [
        (
            DraftText {
                sent_as: SentAs::Emote,
                ..text.as_str().into()
            },
            Loses::Emote,
        ),
        (
            DraftText {
                sent_as: SentAs::Notice,
                ..text.as_str().into()
            },
            Loses::Notice,
        ),
        (
            DraftText {
                read_as: ReadAs::Hidden {
                    reason: String::new(),
                },
                ..text.as_str().into()
            },
            Loses::Hidden,
        ),
    ] {
        let asked = send(&mut account, draft).await;
        let expected = asks(&text, true, Some(loses));
        assert!(
            matches!(asked, Err(SendError::Long(found)) if found == expected),
            "{asked:?}"
        );
    }
    send(&mut account, text.as_str().into())
        .await
        .expect("queued");
    let all = sent(&account, 1).await;
    assert_eq!(all[0]["msgtype"], "m.file");
    account.stop().await;
}

/// Under `off` a message goes as a message while it fits into one event.
/// Past that it asks, says that it cannot go as one, and stays unsent
/// however the user insists.
#[tokio::test(flavor = "multi_thread")]
async fn no_setting_sends_what_does_not_fit() {
    let mut account = start("long-off", mode("off")).await;
    send(&mut account, many_lines().as_str().into())
        .await
        .expect("queued");
    assert_eq!(sent(&account, 1).await[0]["msgtype"], "m.text");

    let text = past_the_limit();
    let expected = asks(&text, false, None);
    for how in [Goes::Setting, Goes::Message] {
        let asked = send(&mut account, goes(&text, how)).await;
        assert!(
            matches!(asked, Err(SendError::Long(found)) if found == expected),
            "{asked:?}"
        );
    }
    let hidden = format!("||a|| {text}");
    let expected = asks(&hidden, false, Some(Loses::Hidden));
    let asked = send(&mut account, hidden.as_str().into()).await;
    assert!(
        matches!(asked, Err(SendError::Long(found)) if found == expected),
        "{asked:?}"
    );
    // The answer that sends it hides nothing in the caption.
    send(&mut account, goes(&hidden, Goes::File(Box::default())))
        .await
        .expect("queued");
    let event = &sent(&account, 2).await[1];
    assert_eq!(event["msgtype"], "m.file");
    assert_eq!(event["body"], "message.md", "no caption");
    account.stop().await;
}

/// An encrypted event has less room than a clear one: the same text goes as
/// a message in the one room and not in the other.
#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_room_takes_less() {
    let between = "x".repeat(50_000);
    for encrypted in [false, true] {
        let mut account = start_in("long-sealed", mode("ask"), encrypted).await;
        let asked = send(&mut account, between.as_str().into()).await;
        let expected = asks(&between, !encrypted, None);
        assert!(
            matches!(asked, Err(SendError::Long(found)) if found == expected),
            "{encrypted}: {asked:?}"
        );
        account.stop().await;
    }
}

/// The reason given for hiding a text is what the reader sees before it, so
/// it is the caption of the file the text goes as.
#[tokio::test(flavor = "multi_thread")]
async fn a_hidden_texts_reason_is_its_caption() {
    let mut account = start("long-reason", mode("ask")).await;
    let hidden = DraftText {
        read_as: ReadAs::Hidden {
            reason: "The ending".to_owned(),
        },
        ..goes(&many_lines(), Goes::File(Box::default()))
    };
    send(&mut account, hidden).await.expect("queued");
    let event = &sent(&account, 1).await[0];
    assert_eq!(event["msgtype"], "m.file");
    assert_eq!(event["body"], "The ending");
    account.stop().await;
}

/// The answer to the question is checked as every send is: a room that
/// became read-only meanwhile gets no file (D350).
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_room_gets_no_file() {
    let mut values = mode("ask");
    values.push((READ_ONLY, json!(true)));
    let mut account = start("long-read-only", values).await;
    let text = many_lines();
    for how in [Goes::File(Box::default()), Goes::Message, Goes::Setting] {
        let refused = send(&mut account, goes(&text, how)).await;
        assert!(
            matches!(refused, Err(SendError::HeldBack(_))),
            "{refused:?}"
        );
    }
    assert_eq!(bodies(&account, UPLOAD).await, Vec::<Vec<u8>>::new());
    account.stop().await;
}

/// A run of `x` of this length, after links to `people` people.
fn naming(people: usize, length: usize) -> DraftText {
    let mut draft = DraftText::default();
    for n in 0..people {
        let start = draft.text.len();
        draft.text.push_str("@P");
        draft.mentions.push(DraftMention {
            range: start..draft.text.len(),
            to: MentionTo::Link(format!("https://matrix.to/#/@person-{n:03}:hs.test")),
        });
        draft.text.push(' ');
    }
    draft.text.push_str(&"x".repeat(length));
    draft
}

/// The longest run of `x` that [`fits_every`] lets through, beside `file`
/// or as a message that mentions `people` people.
fn longest(people: usize, file: Option<&str>, clear: bool) -> usize {
    let (mut fits, mut too_long) = (0, 70_000);
    while fits + 1 < too_long {
        let half = usize::midpoint(fits, too_long);
        if fits_every(&naming(people, half), file, clear) {
            fits = half;
        } else {
            too_long = half;
        }
    }
    fits
}

/// What is asked before a message to several rooms is what each room's
/// actor asks: the longest text it lets through goes out, and one more
/// character is refused by both. For the text beside a file too, and for one
/// that mentions people, each of whom takes some of the event (D236).
#[tokio::test(flavor = "multi_thread")]
async fn several_rooms_are_asked_what_each_room_is() {
    let mut account = start("long-several", mode("ask")).await;
    let (acct, room) = (account.handle.acct(), account.room);
    let name = "notes.txt";
    let file = || ReviewedFile {
        item: Reviewed::new(
            name,
            [0; 32],
            Prepared::text("a note".to_owned(), TextType::Plain),
        )
        .into(),
        name: NameMode::Original,
        confirmed: Vec::new(),
    };
    assert!(longest(100, None, true) + 2000 < longest(0, None, true));
    for (people, with_file) in [(0, false), (0, true), (100, false)] {
        let most = longest(people, with_file.then_some(name), true);
        assert!(longest(people, with_file.then_some(name), false) < most);
        for (length, goes_out) in [(most + 1, false), (most, true)] {
            let (done, told) = oneshot::channel();
            account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
                send_as: SendAs::new(acct),
                room,
                thread: None,
                body: naming(people, length),
                file: with_file.then(file),
                again: false,
                done,
            })));
            let told = account.answer(told).await;
            let refused = matches!(told, Err(BroadcastError::Refused(SendError::TooLarge(_))));
            assert_eq!((told.is_ok(), refused), (goes_out, !goes_out), "{told:?}");
        }
    }
    account.stop().await;
}

/// A picture or file whose caption is too long is refused and kept: with a
/// shorter one it goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_outlives_a_caption_that_is_too_long() {
    let mut account = start("long-caption", mode("ask")).await;
    account.command(Command::RefreshServerFacts {
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        capabilities: Vec::new(),
    });
    let room = account.room;
    let (done, review) = oneshot::channel();
    account.command(Command::PrepareAttachment {
        room,
        thread: None,
        attachment: Attachment {
            bytes: b"a note".to_vec(),
            name: "note.txt".to_owned(),
        },
        original_quality: None,
        done,
    });
    let review = account.answer(review).await.expect("it is prepared");
    let confirmed: Vec<u64> = review.findings.iter().map(|f| f.id).collect();
    for (caption, goes_out) in [(past_the_limit(), false), ("short".to_owned(), true)] {
        let (done, queued) = oneshot::channel();
        account.command(Command::SendAttachment {
            send_as: SendAs::new(account.handle.acct()),
            room,
            target: Target {
                acct: account.handle.acct(),
                room,
            },
            thread: None,
            answers: None,
            send: AttachmentSend {
                item: review.item,
                caption: Some(caption),
                name: NameMode::Neutral,
                confirmed: confirmed.clone(),
            },
            notify: true,
            confirmed: false,
            done,
        });
        let told = account.answer(queued).await;
        let refused = matches!(told, Err(SendError::TooLarge(TooLarge::File)));
        assert_eq!((told.is_ok(), refused), (goes_out, !goes_out), "{told:?}");
    }
    assert_eq!(sent(&account, 1).await[0]["body"], "short");
    account.stop().await;
}

/// Settings that cannot be read ask about a long message and leave a short
/// one alone.
#[tokio::test(flavor = "multi_thread")]
async fn unreadable_settings_ask() {
    let mut account = start("long-unread", mode("sometimes")).await;
    send(&mut account, "short".into()).await.expect("queued");
    let text = many_lines();
    let asked = send(&mut account, text.as_str().into()).await;
    assert!(matches!(asked, Err(SendError::Long(_))), "{asked:?}");
    account.stop().await;
}

/// The extension and the caption of `/paste` are the file's, and the type
/// setting's kind is the one of a file nobody named.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_is_named_and_described_as_the_user_says() {
    let mut values = mode("ask");
    values.pop();
    values.push((FILE_TYPE, json!("text")));
    let mut account = start("long-named", values).await;
    let file = |extension: Option<&str>, caption: Option<&str>| {
        Goes::File(Box::new(AsFile {
            extension: extension.map(str::to_owned),
            caption: caption.map(str::to_owned),
        }))
    };
    for how in [
        file(Some("rs"), Some("A program")),
        file(None, Some("")),
        file(Some("md"), None),
        // Not an extension: the setting's kind.
        file(Some("../rs"), None),
    ] {
        send(&mut account, goes("fn main() {}", how))
            .await
            .expect("queued");
    }
    let all = sent(&account, 4).await;
    let named: Vec<_> = all
        .iter()
        .map(|event| {
            let name = event.get("filename").unwrap_or(&event["body"]);
            (
                name.clone(),
                event["body"].clone(),
                event["info"]["mimetype"].clone(),
            )
        })
        .collect();
    let row = |name: &str, body: &str, mime: &str| (json!(name), json!(body), json!(mime));
    assert_eq!(
        named,
        [
            row("message.rs", "A program", "text/plain"),
            row("message.txt", "message.txt", "text/plain"),
            row("message.md", "fn main() {}", "text/markdown"),
            row("message.txt", "fn main() {}", "text/plain"),
        ]
    );
    account.stop().await;
}

/// A long reply that goes as a file mentions whom it answers exactly when its
/// bell is on, as a short one does (D695).
#[tokio::test(flavor = "multi_thread")]
async fn a_long_reply_mentions_whom_its_bell_says() {
    let mut account = start("long-bell", mode("automatic")).await;
    let text = many_lines();
    for (n, notify, mentions) in [
        (0, true, json!({ "user_ids": ["@carol:hs.test"] })),
        (1, false, json!({})),
    ] {
        let queued = reply_as(&mut account, text.as_str().into(), notify).await;
        queued.expect("queued");
        let sent = &sent(&account, n + 1).await[n];
        assert_eq!(sent["msgtype"], "m.file");
        assert!(sent["m.relates_to"]["m.in_reply_to"].is_object());
        assert_eq!(sent["m.mentions"], mentions);
    }
    account.stop().await;
}

/// A reply and a reply in a thread keep what they answer as files, ask as
/// other messages do, and tell whom the text mentions.
#[tokio::test(flavor = "multi_thread")]
async fn replies_keep_their_place_and_their_mentions() {
    let mut account = start("long-replies", mode("ask")).await;
    let text = format!("Notes\nfor @Carol\n{}", many_lines());
    let at = text.find("@Carol").expect("the mention");
    let draft = |how: Goes| DraftText {
        mentions: vec![DraftMention {
            range: at..at + "@Carol".len(),
            to: MentionTo::Link("https://matrix.to/#/@carol:hs.test".to_owned()),
        }],
        ..goes(&text, how)
    };
    let file = || Goes::File(Box::default());
    let asked = reply(&mut account, draft(Goes::Setting)).await;
    assert!(matches!(asked, Err(SendError::Long(_))), "{asked:?}");
    reply(&mut account, draft(file())).await.expect("queued");

    let (acct, room) = (account.handle.acct(), account.room);
    let hers = row(&account, "hers");
    let (done, resolved) = oneshot::channel();
    let resolve = ThreadCommand::Resolve {
        room,
        row: hers,
        done,
    };
    account.command(Command::Threads(resolve));
    let thread = account.answer(resolved).await.expect("a thread's root");
    account.command(Command::Threads(ThreadCommand::Open { room, thread }));
    let answer = |body, done| {
        Command::Threads(ThreadCommand::Send {
            send_as: SendAs::new(acct),
            target: Target { acct, room },
            room,
            thread,
            body,
            confirmed: false,
            done,
        })
    };
    let (done, asked) = oneshot::channel();
    account.command(answer(draft(Goes::Setting), done));
    let asked = account.answer(asked).await;
    assert!(
        matches!(asked, Err(ThreadError::SendAs(SendError::Long(_)))),
        "{asked:?}"
    );
    let (done, queued) = oneshot::channel();
    account.command(answer(draft(file()), done));
    account.answer(queued).await.expect("queued");

    let all = sent(&account, 2).await;
    for event in &all {
        assert_eq!(event["msgtype"], "m.file");
        assert_eq!(event["body"], "Notes (@Carol)");
        assert_eq!(
            event["m.mentions"],
            json!({ "user_ids": ["@carol:hs.test"] })
        );
    }
    let answers = &all[0]["m.relates_to"];
    assert_eq!(answers["m.in_reply_to"]["event_id"], "$hers:hs.test");
    assert_eq!(all[1]["m.relates_to"]["rel_type"], "m.thread");
    assert_eq!(all[1]["m.relates_to"]["event_id"], "$hers:hs.test");
    account.stop().await;
}

/// What cannot go as a file and does not fit is refused, and nothing is left
/// in the room's queue: an edit, one message to several rooms, and a file
/// whose caption is too long.
#[tokio::test(flavor = "multi_thread")]
async fn what_does_not_fit_and_cannot_be_a_file_is_refused() {
    let mut account = start("long-refused", mode("automatic")).await;
    let (acct, room) = (account.handle.acct(), account.room);
    let (done, edited) = oneshot::channel();
    account.command(Command::ChangeMessage(ChangeMessage {
        send_as: SendAs::new(acct),
        target: Target { acct, room },
        place: Place {
            room,
            thread: None,
            row: row(&account, "own"),
        },
        change: Change::Edit {
            // It would fit once, and an edit holds it twice.
            text: "word ".repeat(8_000).as_str().into(),
            markdown: true,
        },
        done,
    }));
    let edited = account.answer(edited).await;
    assert!(
        matches!(edited, Err(SendError::TooLarge(TooLarge::Edit))),
        "{edited:?}"
    );

    let text = past_the_limit();
    assert!(!fits_every(&text.as_str().into(), None, true));
    let (done, told) = oneshot::channel();
    account.command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
        send_as: SendAs::new(acct),
        room,
        thread: None,
        body: text.as_str().into(),
        file: None,
        again: false,
        done,
    })));
    let told = account.answer(told).await;
    assert!(
        matches!(
            told,
            Err(BroadcastError::Refused(SendError::TooLarge(
                TooLarge::Several
            )))
        ),
        "{told:?}"
    );

    let captioned = Goes::File(Box::new(AsFile {
        extension: None,
        caption: Some(text),
    }));
    let refused = send(&mut account, goes("a", captioned)).await;
    assert!(
        matches!(refused, Err(SendError::TooLarge(TooLarge::File))),
        "{refused:?}"
    );
    assert_eq!(bodies(&account, UPLOAD).await, Vec::<Vec<u8>>::new());

    send(&mut account, "after".into()).await.expect("queued");
    assert_eq!(sent(&account, 1).await[0]["body"], "after");
    account.stop().await;
}
