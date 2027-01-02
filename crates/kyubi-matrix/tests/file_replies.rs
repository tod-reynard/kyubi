// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of files that answer a message or go to a thread (B1060)
//! through a started actor, against matrix-sdk's `MatrixMockServer`: what
//! the event says of the message it answers and of its thread, and that a
//! file which was refused is still there to be sent. Every identifier is
//! synthetic.

use std::time::Duration;

use kyubi_core::attachment::NameMode;
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options, SendError, ToThread};
use kyubi_matrix::account::attachments::{Attachment, AttachmentSend};
use kyubi_matrix::account::rows::RowKey;
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::account::uploads::UploadStands;
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use matrix_sdk::ruma::room_id;
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::actor_timelines::{Account, ROOM};
use crate::message_edits::{ME, open_thread, reply, requests, row, seen, start};

/// Has the homeserver take files, and the account know what it offers.
pub(crate) async fn takes_files(account: &Account) {
    let stored = json!({ "content_uri": "mxc://hs.test/note" });
    Mock::given(path_regex("/media/.*/upload"))
        .respond_with(ResponseTemplate::new(200).set_body_json(stored))
        .mount(account.server.server())
        .await;
    // matrix-sdk asks for the largest upload before each one, at one of the
    // two addresses, as the server's versions say.
    let largest = json!({ "m.upload.size": 1_000_000 });
    Mock::given(path_regex("/media/.*config"))
        .respond_with(ResponseTemplate::new(200).set_body_json(largest))
        .mount(account.server.server())
        .await;
    // Which steps a file needs depends on the network policy.
    account.command(Command::RefreshServerFacts {
        policy: kyubi_core::egress::NetworkPolicy::Direct,
        capabilities: Vec::new(),
    });
}

/// Prepares a note, for `thread` or the room, as its dialog sends it.
pub(crate) async fn note(account: &mut Account, thread: Option<ThreadKey>) -> AttachmentSend {
    prepared(account, thread, b"a note".to_vec(), "note.txt").await
}

/// Prepares the file `name`, with all that is found in it confirmed.
async fn prepared(
    account: &mut Account,
    thread: Option<ThreadKey>,
    bytes: Vec<u8>,
    name: &str,
) -> AttachmentSend {
    let (done, review) = oneshot::channel();
    account.command(Command::PrepareAttachment {
        room: account.room,
        thread,
        attachment: Attachment {
            bytes,
            name: name.to_owned(),
        },
        original_quality: None,
        done,
    });
    let review = account.answer(review).await.expect("it is prepared");
    AttachmentSend {
        item: review.item,
        caption: Some("see this".to_owned()),
        name: NameMode::Neutral,
        confirmed: review.findings.iter().map(|f| f.id).collect(),
    }
}

/// Sends `file` as `send_as` and gives the answer; `notify` is what the bell
/// of an answer says.
pub(crate) async fn send(
    account: &mut Account,
    file: &AttachmentSend,
    thread: Option<ThreadKey>,
    answers: Option<RowKey>,
    send_as: SendAs,
    notify: bool,
) -> Result<(), SendError> {
    let (done, queued) = oneshot::channel();
    account.command(Command::SendAttachment {
        send_as,
        room: account.room,
        target: Target {
            acct: account.handle.acct(),
            room: account.room,
        },
        thread: thread.map(|thread| ToThread {
            thread,
            confirmed: false,
        }),
        answers,
        send: file.clone(),
        notify,
        confirmed: false,
        done,
    });
    account.answer(queued).await
}

/// The first event the homeserver was sent.
async fn sent(account: &Account) -> Value {
    requests(account, "/send/", 1).await[0].1.clone()
}

/// A file attached while the draft answers a message says so, and mentions
/// that message's sender, as a text does.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_answers_a_message() {
    let (mut account, _queue) = start("file-reply").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let answers = Some(row(&account, "another's"));
    let file = note(&mut account, None).await;
    let queued = send(&mut account, &file, None, answers, me, true).await;
    queued.expect("it is queued");
    let sent = sent(&account).await;
    assert_eq!(sent["msgtype"], "m.file");
    assert_eq!(sent["body"], "see this");
    assert_eq!(
        sent["m.relates_to"],
        json!({ "m.in_reply_to": { "event_id": "$other:hs.test" } })
    );
    assert_eq!(sent["m.mentions"]["user_ids"], json!(["@carol:hs.test"]));
    account.stop().await;
}

/// With the bell turned off, the file answers the message and mentions nobody
/// (D695).
#[tokio::test(flavor = "multi_thread")]
async fn a_file_with_the_bell_off_mentions_nobody() {
    let (mut account, _queue) = start("file-silent").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let answers = Some(row(&account, "another's"));
    let file = note(&mut account, None).await;
    let queued = send(&mut account, &file, None, answers, me, false).await;
    queued.expect("it is queued");
    let sent = sent(&account).await;
    let relation = &sent["m.relates_to"];
    assert_eq!(relation["m.in_reply_to"]["event_id"], "$other:hs.test");
    assert_eq!(sent["m.mentions"], json!({}));
    account.stop().await;
}

/// A file attached in a thread goes to that thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_goes_to_a_thread() {
    let (mut account, _queue) = start("file-thread").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let (_root, thread) = open_thread(&mut account).await;
    let file = note(&mut account, Some(thread)).await;
    let queued = send(&mut account, &file, Some(thread), None, me, true).await;
    queued.expect("it is queued");
    let sent = sent(&account).await;
    assert_eq!(sent["msgtype"], "m.file");
    let relation = &sent["m.relates_to"];
    assert_eq!(relation["rel_type"], "m.thread");
    assert_eq!(relation["event_id"], "$text:hs.test");
    // Answering a message is only for clients that know no threads.
    assert_eq!(relation["is_falling_back"], true);
    account.stop().await;
}

/// A text and a file that answer one message of a thread stay in the thread
/// and name that message, which is no fallback for clients without threads
/// (D1437); a message of the room that the thread doesn't hold is refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_in_a_thread_names_its_message() {
    let (mut account, _queue) = start("thread-answer").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let (_root, thread) = open_thread(&mut account).await;
    let first = reply(&account, "first reply").expect("the thread's first reply");
    let elsewhere = row(&account, "another's");
    for (to, goes) in [(elsewhere, false), (first, true)] {
        let (done, queued) = oneshot::channel();
        account.command(Command::SendReply {
            send_as: me,
            room: account.room,
            target: Target {
                acct: account.handle.acct(),
                room: account.room,
            },
            thread: Some(ToThread {
                thread,
                confirmed: false,
            }),
            row: to,
            body: "yes".into(),
            notify: true,
            confirmed: false,
            done,
        });
        assert_eq!(account.answer(queued).await.is_ok(), goes, "row {to:?}");
    }
    requests(&account, "/send/", 1).await;
    let file = note(&mut account, Some(thread)).await;
    let queued = send(&mut account, &file, Some(thread), Some(first), me, true).await;
    queued.expect("it is queued");
    let sent = requests(&account, "/send/", 2).await;
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].1["body"], "yes");
    assert_eq!(sent[1].1["msgtype"], "m.file");
    for (_, event) in &sent {
        let relation = &event["m.relates_to"];
        assert_eq!(relation["rel_type"], "m.thread");
        assert_eq!(relation["event_id"], "$text:hs.test");
        assert_eq!(relation["m.in_reply_to"]["event_id"], "$first:hs.test");
        assert_ne!(relation["is_falling_back"], true, "{relation}");
    }
    account.stop().await;
}

/// A message of a thread that was deleted meanwhile is answered no more: the
/// deleted event says no longer which thread it was in, and an answer to it
/// would begin one of its own (B1842).
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_message_of_a_thread_is_not_answered() {
    let (mut account, queue) = start("deleted-answer").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let (_root, thread) = open_thread(&mut account).await;
    let first = reply(&account, "first reply").expect("the thread's first reply");
    queue.push(json!({
        "pos": "2",
        "lists": { "all_rooms": { "count": 1 } },
        "rooms": { ROOM: { "timeline": [{
            "type": "m.room.redaction",
            "event_id": "$gone:hs.test",
            "sender": ME,
            "origin_server_ts": 2_000,
            "content": { "redacts": "$first:hs.test" },
        }] } },
    }));
    account
        .until(|account| reply(account, "first reply").is_none())
        .await;
    let file = note(&mut account, Some(thread)).await;
    let queued = send(&mut account, &file, Some(thread), Some(first), me, true).await;
    assert!(matches!(queued, Err(SendError::NoSuchRow)), "{queued:?}");
    // What is written in the thread still goes there.
    let queued = send(&mut account, &file, Some(thread), None, me, true).await;
    queued.expect("it is queued");
    let relation = &sent(&account).await["m.relates_to"];
    assert_eq!(relation["event_id"], "$text:hs.test");
    account.stop().await;
}

/// A file that was refused stays with the account until it goes or is taken
/// away, so that pressing Send again sends it.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_file_can_be_sent_again() {
    let (mut account, _queue) = start("file-again").await;
    takes_files(&account).await;
    let file = note(&mut account, None).await;
    let answers = Some(row(&account, "another's"));
    let stranger = SendAs::new(kyubi_matrix::storage::AcctId::new_random());
    let refused = send(&mut account, &file, None, answers, stranger, true).await;
    assert!(matches!(refused, Err(SendError::Refused(_))), "{refused:?}");
    account.settle().await;
    assert_eq!(seen(&account, "/media/").await.len(), 0);

    let me = SendAs::new(account.handle.acct());
    let queued = send(&mut account, &file, None, answers, me, true).await;
    queued.expect("it is queued");
    let relation = &sent(&account).await["m.relates_to"];
    assert_eq!(relation["m.in_reply_to"]["event_id"], "$other:hs.test");
    let again = send(&mut account, &file, None, None, me, true).await;
    assert!(again.is_err(), "one file goes out once");
    account.stop().await;
}

/// A file in which something was found goes out only once the user confirmed
/// that, and can be confirmed after it was refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_goes_once_what_was_found_is_confirmed() {
    let (mut account, _queue) = start("file-found").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let answers = Some(row(&account, "another's"));
    // It names its author.
    let bytes = include_bytes!("../../kyubi-media/tests/corpus/document.pdf").to_vec();
    let file = prepared(&mut account, None, bytes, "document.pdf").await;
    assert!(!file.confirmed.is_empty(), "something is found");
    let unconfirmed = AttachmentSend {
        confirmed: Vec::new(),
        ..file.clone()
    };
    let refused = send(&mut account, &unconfirmed, None, answers, me, true).await;
    assert!(refused.is_err());
    account.settle().await;
    assert_eq!(seen(&account, "/media/").await.len(), 0);
    let queued = send(&mut account, &file, None, answers, me, true).await;
    queued.expect("it is queued");
    let relation = &sent(&account).await["m.relates_to"];
    assert_eq!(relation["m.in_reply_to"]["event_id"], "$other:hs.test");
    account.stop().await;
}

/// How each upload the account told of stood, one after another.
fn stood(account: &Account) -> Vec<UploadStands> {
    account.uploads.iter().map(|now| now.stands).collect()
}

/// An upload is told of from when it is queued until the homeserver has the
/// file, with its name, its room and how much of it is sent (D1365).
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_is_told_of_until_it_is_done() {
    let (mut account, _queue) = start("upload-told").await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let file = note(&mut account, None).await;
    let queued = send(&mut account, &file, None, None, me, true).await;
    queued.expect("it is queued");
    let done = |account: &Account| stood(account).contains(&UploadStands::Done);
    account.until(done).await;
    let (first, last) = (&account.uploads[0], account.uploads.last());
    let last = last.expect("one came");
    assert_eq!(first.stands, UploadStands::Going);
    assert_eq!((first.room, first.sent, first.bytes), (account.room, 0, 6));
    assert_eq!(first.name, "file.txt");
    assert_eq!((last.id, last.stands), (first.id, UploadStands::Done));
    // Nothing of it goes on, and the message is sent.
    assert_eq!(sent(&account).await["body"], "see this");
    account.stop().await;
}

/// A text that is sent is no upload.
#[tokio::test(flavor = "multi_thread")]
async fn a_text_is_no_upload() {
    let (mut account, _queue) = start("upload-text").await;
    let queue = account.client.get_room(room_id!("!history:hs.test"));
    let queue = queue.expect("the room").send_queue();
    let text = RoomMessageEventContent::text_plain("hello");
    queue.send(text.into()).await.expect("it is queued");
    let _sent = sent(&account).await;
    account.settle().await;
    assert_eq!(account.uploads, []);
    account.stop().await;
}

/// An upload that is taken back while it is sent ends at once, and no message
/// of it goes out.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_is_cancelled() {
    let (mut account, _queue) = start("upload-cancelled").await;
    takes_long(&account).await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let file = note(&mut account, None).await;
    let queued = send(&mut account, &file, None, None, me, true).await;
    queued.expect("it is queued");
    // All of it has left, and the homeserver has not answered.
    account
        .until(|account| account.uploads.iter().any(|now| now.sent == now.bytes))
        .await;
    let id = account.uploads[0].id;
    account.command(Command::CancelUpload { id });
    let over = |account: &Account| stood(account).contains(&UploadStands::Cancelled);
    account.until(over).await;
    account.settle().await;
    assert_eq!(stood(&account).last(), Some(&UploadStands::Cancelled));
    assert_eq!(seen(&account, "/send/").await, []);
    account.stop().await;
}

/// One the homeserver refuses says so, and another that fails on the way
/// waits.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_fails_says_how() {
    for (code, name) in [(403, "upload-refused"), (500, "upload-waits")] {
        let (mut account, _queue) = start(name).await;
        let error = json!({ "errcode": "M_FORBIDDEN", "error": "no" });
        Mock::given(path_regex("/media/.*/upload"))
            .respond_with(ResponseTemplate::new(code).set_body_json(error))
            .mount(account.server.server())
            .await;
        takes_files(&account).await;
        let me = SendAs::new(account.handle.acct());
        let file = note(&mut account, None).await;
        let queued = send(&mut account, &file, None, None, me, true).await;
        queued.expect("it is queued");
        let failed = |account: &Account| {
            let told = stood(account).pop();
            told.is_some_and(|stands| stands != UploadStands::Going)
        };
        account.until(failed).await;
        let refused = matches!(stood(&account).last(), Some(UploadStands::Refused(_)));
        assert_eq!(refused, code == 403, "{:?}", stood(&account));
        assert!(refused || stood(&account).last() == Some(&UploadStands::Waits));
        account.stop().await;
    }
}

/// Lets the homeserver take a minute for an upload.
async fn takes_long(account: &Account) {
    let stored = json!({ "content_uri": "mxc://hs.test/slow" });
    let slow = ResponseTemplate::new(200)
        .set_body_json(stored)
        .set_delay(Duration::from_secs(60));
    Mock::given(path_regex("/media/.*/upload"))
        .respond_with(slow)
        .mount(account.server.server())
        .await;
}

/// An upload that a stop cut off is told of again by the next start, and one
/// that was being taken back is not there any more.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_is_told_of_again_after_a_restart() {
    let (mut account, _queue) = start("upload-again").await;
    takes_long(&account).await;
    takes_files(&account).await;
    let me = SendAs::new(account.handle.acct());
    let file = note(&mut account, None).await;
    let queued = send(&mut account, &file, None, None, me, true).await;
    queued.expect("it is queued");
    let all = |account: &Account| account.uploads.iter().any(|now| now.sent == now.bytes);
    account.until(all).await;
    let before = account.uploads[0].id;

    let mut account = account.start_again(Options::default()).await;
    // The client is the same one here, and has nothing more to say of how
    // much is sent.
    account.until(|account| !account.uploads.is_empty()).await;
    let again = account.uploads[0].clone();
    assert!(again.id > before);
    assert_eq!(
        (again.room, again.name.as_str()),
        (account.room, "file.txt")
    );

    // Stopped at once, the cancel holds all the same.
    account.command(Command::CancelUpload { id: again.id });
    let mut account = account.start_again(Options::default()).await;
    account.settle().await;
    assert_eq!(account.uploads, []);
    assert_eq!(seen(&account, "/send/").await, []);
    account.stop().await;
}
