// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of turning encrypted room state on in a room that exists, and of
//! sending it again (D1093, D1094; component 185), through a started actor
//! against matrix-sdk's `MatrixMockServer`: what leaves and in which form,
//! what is left out and said to be, and when it goes out for somebody the
//! user has invited. Every identifier is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kyubi_core::encrypted_state::Shown;
use kyubi_core::moderation::{Act, Warning};
use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options};
use kyubi_matrix::account::crypto::Invitee;
use kyubi_matrix::account::filter::TimelineClaims;
use kyubi_matrix::account::moderation::{Answer, Batch, Failure, ModerationCommand, Pair, stopper};
use kyubi_matrix::account::resend_state::{ResendError, ResendOutcome, Resent};
use kyubi_matrix::account::room_admin::{EditAnswer, Question, RoomChange, RoomEdit};
use kyubi_matrix::account::send_as::SendAs;
use matrix_sdk::ruma::{mxc_uri, user_id};
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::actor_timelines::{Account, ROOM, create};
use crate::encrypted_state::{
    Server, Session, answer_encrypted, can_encrypt, first, listed, marks, name, plain_name, start,
    state, states_sent,
};

const FLAG: &str = "io.element.msc4362.encrypt_state_events";
const BOB: &str = "@bob:hs.test";

/// Answers a GET of `path` with `body`.
pub(crate) async fn answers(account: &Account, path: &str, body: Value) {
    Mock::given(path_regex(path))
        .and(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(account.server.server())
        .await;
}

/// Sets the account up to send state to a room that has `states`, where it
/// has the power `power`.
async fn may_send(account: &Account, power: i64, states: &[Value]) {
    can_encrypt(account).await;
    let own = account.client.user_id().expect("logged in").to_string();
    let levels = json!({
        "users": { own: power },
        "events": { "m.room.topic": 60 },
    });
    answers(account, r"/state/m\.room\.power_levels/$", levels).await;
    answers(account, "/state$", json!(states)).await;
    let sent = json!({ "event_id": "$sent" });
    let sent = ResponseTemplate::new(200).set_body_json(sent);
    answer_encrypted(account, sent.clone()).await;
    Mock::given(path_regex(r"/state/m\.room\.(encryption|name)/"))
        .and(method("PUT"))
        .respond_with(sent)
        .mount(account.server.server())
        .await;
}

async fn edit(account: &Account, edits: Vec<RoomEdit>) -> Vec<EditAnswer> {
    let agreed = |edit: &RoomEdit| {
        matches!(edit, RoomEdit::EncryptState).then_some(Question::Setting(Warning::CannotUndo))
    };
    let changes: Vec<_> = edits
        .into_iter()
        .map(|edit| RoomChange {
            room: account.room,
            agreed: agreed(&edit),
            edit,
        })
        .collect();
    let mut answers = vec![EditAnswer::Ready; changes.len()];
    let (answer, mut heard) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    account.command(Command::Moderation(ModerationCommand::Edit {
        changes,
        dry: false,
        stop,
        answers: answer,
    }));
    while let Some((at, answer)) = heard.recv().await {
        answers[at] = answer;
    }
    answers
}

async fn resend(account: &mut Account) -> ResendOutcome {
    let (done, answer) = oneshot::channel();
    let (_stopper, stop) = stopper();
    account.command(Command::Moderation(ModerationCommand::ResendState {
        room: account.room,
        stop,
        done,
    }));
    account.answer(answer).await
}

/// What a request sent to `path` had in it, the last one.
async fn body_of(account: &Account, path: &str) -> Value {
    let requests = account.server.server().received_requests().await;
    let sent = requests.unwrap_or_default().into_iter().rev();
    let mut sent = sent.filter(|r| r.method.as_str() == "PUT" && r.url.path().contains(path));
    let sent = sent.next().expect("it was sent");
    serde_json::from_slice(&sent.body).expect("JSON")
}

/// Whether `text` left in the clear.
async fn told(account: &Account, text: &str) -> bool {
    let requests = account.server.server().received_requests().await;
    let mut sent = requests.unwrap_or_default().into_iter();
    sent.any(|r| String::from_utf8_lossy(&r.body).contains(text))
}

fn topic(text: &str) -> Value {
    let content = json!({ "topic": text });
    state("m.room.topic", "", "$topic:hs.test", 3, &content)
}

fn encryption(on: bool) -> Value {
    let content = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "rotation_period_msgs": 50,
        FLAG: on,
    });
    state("m.room.encryption", "", "$encryption:hs.test", 1, &content)
}

/// The flag goes beside what the room's encryption was, then what the room
/// has goes out encrypted, but for its picture and what others say of
/// themselves; and a new name of the same save doesn't leave in the clear.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_exists_gets_its_state_encrypted() {
    let server = Server::new(first(false), Vec::new());
    let account = start("sealed-later", &server, &[]).await;
    let picture = json!({ "url": "mxc://hs.test/tree" });
    let call = json!({ "device_id": "BOB" });
    let states = [
        create(),
        encryption(true),
        plain_name("Plain", "$plain:hs.test", 2),
        topic("Beans"),
        state("m.room.avatar", "", "$avatar:hs.test", 4, &picture),
        state(
            "m.call.member",
            "_@bob:hs.test_BOB",
            "$call:hs.test",
            5,
            &call,
        ),
        state(
            "m.room.server_acl",
            "",
            "$acl:hs.test",
            6,
            &json!({ "allow": ["*"] }),
        ),
    ];
    may_send(&account, 100, &states).await;
    let held = encryption(false)["content"].clone();
    answers(&account, r"/state/m\.room\.encryption/$", held).await;
    answers(
        &account,
        r"/state/m\.room\.name/$",
        json!({ "name": "Plain" }),
    )
    .await;

    let answers = edit(
        &account,
        vec![RoomEdit::Name("Orchard".into()), RoomEdit::EncryptState],
    )
    .await;
    assert_eq!(answers, [EditAnswer::Done, EditAnswer::Done]);
    assert_eq!(
        states_sent(&account).await,
        [
            "m.room.encryption/",
            "m.room.encrypted/m.room.name:",
            "m.room.encrypted/m.room.topic:",
            "m.room.encrypted/m.room.name:",
        ]
    );
    let sent = body_of(&account, "m.room.encryption/").await;
    assert_eq!(sent, encryption(true)["content"]);
    assert!(!told(&account, "Orchard").await);
    account.stop().await;
}

/// Where the flag is refused, a new name of the same save isn't sent at all;
/// and a dry run asks first.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_flag_keeps_the_new_name_back() {
    let server = Server::new(first(false), Vec::new());
    let mut account = start("sealed-later-refused", &server, &[]).await;
    may_send(&account, 10, &[]).await;
    let held = encryption(false)["content"].clone();
    answers(&account, r"/state/m\.room\.encryption/$", held).await;
    let answers = edit(
        &account,
        vec![RoomEdit::Name("Orchard".into()), RoomEdit::EncryptState],
    )
    .await;
    let names: Vec<_> = answers.iter().map(EditAnswer::name).collect();
    assert_eq!(names, ["not_encrypted", "level"]);
    assert_eq!(states_sent(&account).await, [""; 0]);
    account.settle().await;
    account.stop().await;
}

/// What can be read goes out again as it is; what can't, what was deleted and
/// what the account may not change stays, and is counted.
#[tokio::test(flavor = "multi_thread")]
async fn sending_again_leaves_out_what_it_can_not_send() {
    let (mut known, mut unknown) = (Session::new(), Session::new());
    let garden = name(&mut known, "$name:hs.test", 10, "Garden");
    let server = Server::new(first(true), vec![garden.clone()]);
    let mut account = start("sealed-again", &server, &[&known]).await;
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    let inner = |kind, key, content| (kind, Some(key), content);
    let states = [
        encryption(true),
        plain_name("Old", "$old:hs.test", 2),
        garden,
        known.seal(
            "$topic:hs.test",
            11,
            "m.room.topic:",
            inner("m.room.topic", "", json!({ "topic": "Beans" })),
        ),
        unknown.seal(
            "$widget:hs.test",
            12,
            "a.widget:one",
            inner("a.widget", "one", json!({ "url": "one" })),
        ),
        state(
            "m.room.encrypted",
            "m.room.pinned_events:",
            "$gone:hs.test",
            13,
            &json!({}),
        ),
    ];
    // Enough for the name, not for the topic.
    may_send(&account, 50, &states).await;
    let outcome = resend(&mut account).await;
    let found = Resent {
        sent: 1,
        locked: 1,
        not_allowed: 1,
        refused: 0,
        picture: false,
        ended: None,
    };
    assert_eq!(outcome, Ok(found));
    assert_eq!(
        states_sent(&account).await,
        ["m.room.encrypted/m.room.name:"]
    );
    assert!(!told(&account, "Garden").await);
    account.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_again_where_the_state_is_not_encrypted() {
    let server = Server::new(first(false), Vec::new());
    let mut account = start("sealed-again-off", &server, &[]).await;
    may_send(&account, 100, &[]).await;
    let held = encryption(false)["content"].clone();
    answers(&account, r"/state/m\.room\.encryption/$", held).await;
    assert_eq!(resend(&mut account).await, Err(ResendError::NotEncrypted));
    assert_eq!(states_sent(&account).await, [""; 0]);
    account.stop().await;
}

/// One value that the homeserver never takes keeps none of the others back,
/// and is tried once.
#[tokio::test(flavor = "multi_thread")]
async fn a_value_that_is_refused_keeps_no_other_back() {
    let server = Server::new(first(true), Vec::new());
    let mut account = start("sealed-again-large", &server, &[]).await;
    let large = json!({ "errcode": "M_TOO_LARGE", "error": "" });
    Mock::given(path_regex(r"/state/m\.room\.encrypted/m\.room\.name"))
        .and(method("PUT"))
        .respond_with(ResponseTemplate::new(413).set_body_json(large))
        .mount(account.server.server())
        .await;
    let states = [
        encryption(true),
        plain_name("Garden", "$name:hs.test", 2),
        topic("Beans"),
    ];
    may_send(&account, 100, &states).await;
    let found = resend(&mut account).await.expect("the topic went");
    assert_eq!((found.sent, found.refused, found.ended), (1, 1, None));
    assert_eq!(
        states_sent(&account).await,
        [
            "m.room.encrypted/m.room.name:",
            "m.room.encrypted/m.room.topic:"
        ]
    );
    account.stop().await;
}

/// A homeserver that asks for a pause each time ends it, after as many tries
/// as any other act has.
#[tokio::test(flavor = "multi_thread")]
async fn a_homeserver_that_keeps_putting_it_off_ends_it() {
    let server = Server::new(first(true), Vec::new());
    let mut account = start("sealed-again-limited", &server, &[]).await;
    let later = json!({ "errcode": "M_LIMIT_EXCEEDED", "error": "", "retry_after_ms": 1 });
    let later = ResponseTemplate::new(429).set_body_json(later);
    answer_encrypted(&account, later).await;
    let states = [
        encryption(true),
        plain_name("Garden", "$name:hs.test", 2),
        topic("Beans"),
    ];
    may_send(&account, 100, &states).await;
    let outcome = resend(&mut account).await;
    assert_eq!(outcome, Err(ResendError::Failed(Failure::TooManyTries)));
    let tries = states_sent(&account).await;
    assert_eq!(tries.len(), 6, "the core's five, and the last: {tries:?}");
    account.stop().await;
}

/// The room of `first(true)`, whose history is `visibility`.
fn room_with(visibility: &str) -> Value {
    let mut told = first(true);
    let states = &mut told["rooms"][ROOM]["required_state"];
    let content = json!({ "history_visibility": visibility });
    let states = states.as_array_mut().expect("a list");
    states.push(state(
        "m.room.history_visibility",
        "",
        "$history:hs.test",
        2,
        &content,
    ));
    told
}

/// Invites Bob, by a batch or by the command for one.
async fn invite(account: &mut Account, by_batch: bool) {
    Mock::given(path_regex("/invite$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .mount(account.server.server())
        .await;
    let user = user_id!("@bob:hs.test").to_owned();
    if !by_batch {
        let (done, answer) = oneshot::channel();
        account.command(Command::Invite {
            room: account.room,
            user: Invitee(user),
            reason: None,
            own: None,
            done,
        });
        account.answer(answer).await.expect("it goes out");
        return;
    }
    let absent = json!({ "errcode": "M_NOT_FOUND", "error": "" });
    Mock::given(path_regex(r"/state/m\.room\.member/"))
        .respond_with(ResponseTemplate::new(404).set_body_json(absent))
        .mount(account.server.server())
        .await;
    let (done, person) = oneshot::channel();
    account.command(Command::Moderation(ModerationCommand::Person {
        id: BOB.to_owned(),
        done,
    }));
    let user = account.answer(person).await.expect("a user ID");
    let (answers, mut heard) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    account.command(Command::Moderation(ModerationCommand::Act {
        batch: Batch {
            act: Act::Invite,
            pairs: vec![Pair {
                room: account.room,
                user,
                agreed: None,
                own: None,
            }],
            answers: false,
            pattern: false,
            yes: true,
            unshared: false,
            ahead: Vec::new(),
            reason: None,
        },
        stop,
        answers,
    }));
    let answer = heard.recv().await.expect("an answer").1;
    assert_eq!(answer.name(), Answer::Done.name());
}

/// Whoever is invited can have the key at once, unless the room's history
/// starts with the join, so the name goes out again right after it.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_has_the_name_sent_again() {
    for (of, history, by_batch) in [
        ("sealed-invited", "invited", false),
        ("sealed-invited-batch", "invited", true),
        // The SDK doesn't say which keys went along.
        ("sealed-invited-shared", "shared", false),
    ] {
        let mut session = Session::new();
        let garden = name(&mut session, "$name:hs.test", 10, "Garden");
        let server = Server::new(room_with(history), vec![garden.clone()]);
        let mut account = start(of, &server, &[&session]).await;
        account
            .until(|account| listed(account) == Some("Garden"))
            .await;
        may_send(&account, 100, &[encryption(true), garden]).await;
        // The keys of a shared history.
        let sizes = json!({ "m.upload.size": 1_000_000 });
        answers(&account, "/media/config$", sizes).await;
        let upload = account.server.mock_upload().ignore_access_token();
        upload.ok(mxc_uri!("mxc://hs.test/keys")).mount().await;
        invite(&mut account, by_batch).await;
        account.settle().await;
        assert_eq!(
            states_sent(&account).await,
            ["m.room.encrypted/m.room.name:"],
            "{of}"
        );
        account.stop().await;
    }
}

/// Where the history starts with the join, nothing is sent for the join
/// itself, which would show that the user is online: the name follows the
/// user's next message after it, also over a restart.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_join_the_name_waits_for_the_users_next_message() {
    let mut session = Session::new();
    let garden = name(&mut session, "$name:hs.test", 10, "Garden");
    let server = Server::new(room_with("joined"), vec![garden.clone()]);
    let mut account = start("sealed-joined", &server, &[&session]).await;
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    may_send(&account, 100, &[encryption(true), garden]).await;
    invite(&mut account, false).await;
    account.settle().await;
    let joined_by_now = Arc::new(AtomicBool::new(false));
    let has = Arc::clone(&joined_by_now);
    Mock::given(path_regex(r"/state/m\.room\.member/"))
        .respond_with(move |_: &Request| {
            let joined = has.load(Ordering::SeqCst);
            let membership = if joined { "join" } else { "invite" };
            ResponseTemplate::new(200).set_body_json(json!({ "membership": membership }))
        })
        .mount(account.server.server())
        .await;
    say(&mut account).await;
    assert_eq!(states_sent(&account).await, [""; 0], "before the join");

    let mut account = account.start_again(Options::default()).await;
    let joined = json!({ "membership": "join" });
    server.tell(&[state("m.room.member", BOB, "$bob:hs.test", 20, &joined)]);
    joined_by_now.store(true, Ordering::SeqCst);
    account.settle().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(states_sent(&account).await, [""; 0], "after the join");
    for round in ["with the next message", "once only"] {
        say(&mut account).await;
        assert_eq!(
            states_sent(&account).await,
            ["m.room.encrypted/m.room.name:"],
            "{round}"
        );
    }
    account.stop().await;
}

/// A message that could not leave when it was written goes out by itself
/// once Kyubi is back. The user does nothing then, so nothing follows it,
/// though somebody they invited has joined.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_left_over_brings_no_name_with_it() {
    let mut session = Session::new();
    let garden = name(&mut session, "$name:hs.test", 10, "Garden");
    let server = Server::new(room_with("joined"), vec![garden.clone()]);
    let mut account = start("sealed-left-over", &server, &[&session]).await;
    account
        .until(|account| listed(account) == Some("Garden"))
        .await;
    may_send(&account, 100, &[encryption(true), garden]).await;
    invite(&mut account, false).await;
    account.settle().await;
    let up = Arc::new(AtomicBool::new(false));
    let answers = Arc::clone(&up);
    Mock::given(path_regex(r"/send/m\.room\.encrypted/"))
        .respond_with(move |_: &Request| {
            if answers.load(Ordering::SeqCst) {
                ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$said" }))
            } else {
                ResponseTemplate::new(502)
            }
        })
        .mount(account.server.server())
        .await;
    say(&mut account).await;
    let joined = json!({ "membership": "join" });
    let joined = state("m.room.member", BOB, "$bob:hs.test", 20, &joined);
    member_is(&account, "join").await;

    let mut account = account.start_again(Options::default()).await;
    server.tell(&[joined]);
    account.settle().await;
    let before = messages_tried(&account).await;
    up.store(true, Ordering::SeqCst);
    let mut account = account.start_again(Options::default()).await;
    for _ in 0..100 {
        if messages_tried(&account).await > before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(messages_tried(&account).await > before, "it goes out");
    account.settle().await;
    // The name of the test for a join is there after half a second.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(states_sent(&account).await, [""; 0]);
    say(&mut account).await;
    assert_eq!(
        states_sent(&account).await,
        ["m.room.encrypted/m.room.name:"],
        "with the next one the user writes"
    );
    account.stop().await;
}

/// How often a message was sent, with or without success.
async fn messages_tried(account: &Account) -> usize {
    let requests = account.server.server().received_requests().await;
    let sent = requests.unwrap_or_default().into_iter();
    sent.filter(|r| r.url.path().contains("/send/m.room.encrypted/"))
        .count()
}

/// The homeserver says that Bob's membership is `membership`.
async fn member_is(account: &Account, membership: &str) {
    let content = json!({ "membership": membership });
    answers(account, r"/state/m\.room\.member/", content).await;
}

/// Sends a message to the room and waits until all it brings with it is over.
async fn say(account: &mut Account) {
    Mock::given(path_regex(r"/send/m\.room\.encrypted/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "event_id": "$said" })))
        .mount(account.server.server())
        .await;
    account.open(TimelineClaims::none()).await;
    let (done, sent) = oneshot::channel();
    account.command(Command::SendText {
        send_as: SendAs::new(account.handle.acct()),
        room: account.room,
        body: "Hello".to_owned().into(),
        done,
    });
    account.answer(sent).await.expect("the message is queued");
    account.settle().await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    account.settle().await;
}

/// What the room shows once it is all encrypted.
#[tokio::test(flavor = "multi_thread")]
async fn a_name_that_was_sent_again_loses_its_mark() {
    let mut session = Session::new();
    let server = Server::new(first(true), Vec::new());
    let mut account = start("sealed-mark", &server, &[&session]).await;
    let mark = |account: &Account| marks(account).map(|marks| marks.name);
    account
        .until(|account| mark(account) == Some(Shown::PlainMarked))
        .await;
    server.tell(&[name(&mut session, "$name:hs.test", 10, "Plain")]);
    account
        .until(|account| mark(account) == Some(Shown::Sealed))
        .await;
    account.stop().await;
}
