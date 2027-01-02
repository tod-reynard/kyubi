// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the acts on several messages (D1011) through a started
//! actor, against matrix-sdk's `MatrixMockServer`: reactions and reports go
//! out one after the other in the order of the messages, wait while they are
//! paused and stop when they are cancelled; a reaction goes only where the
//! account has none and is taken back by its event; one refused message does
//! not hold up the others; and pins of several are one change of the room's
//! list. Every identifier is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kyubi_matrix::account::actor::{Command, Options, SendError};
use kyubi_matrix::account::message_acts::{MessagesAct, MessagesAnswers, MessagesCommand};
use kyubi_matrix::account::moderation::{Failure, Stopper, stopper};
use kyubi_matrix::account::pins::{PinChange, PinCommand, pin_reply};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::RowKey;
use kyubi_matrix::account::send_as::{SendAs, Target};
use matrix_sdk::ruma::owned_event_id;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

use crate::actor_timelines::{Account, ROOM, STEP};
use crate::message_edits::{open_thread, reply, requests, row, seen, start_with};

const REACTIONS: &str = "/send/m.reaction/";

fn acct(account: &Account) -> SendAs {
    use kyubi_matrix::account::actor::AccountHandle as _;
    SendAs::new(account.handle.acct())
}

fn react(account: &Account, adds: bool, send_as: SendAs) -> MessagesAct {
    MessagesAct::React {
        key: "+".to_owned(),
        adds,
        send_as,
        target: Target {
            acct: send_as.acct,
            room: account.room,
        },
    }
}

/// An act that was asked for: what steers it, and its answers.
struct Run {
    stopper: Stopper,
    answers: MessagesAnswers,
}

impl Run {
    async fn next(&mut self) -> Option<(usize, Result<(), Failure>)> {
        let next = tokio::time::timeout(STEP, self.answers.recv()).await;
        next.expect("an answer comes")
    }

    /// Every answer still to come, by its message's place.
    async fn rest(&mut self) -> Vec<(usize, Result<(), Failure>)> {
        let mut all = Vec::new();
        while let Some(answer) = self.next().await {
            all.push(answer);
        }
        all
    }
}

/// Asks for `act` on `rows`, paused from the start where `held` says so.
async fn begin(
    account: &mut Account,
    act: MessagesAct,
    rows: Vec<RowKey>,
    held: bool,
) -> Result<Run, SendError> {
    let (stopper, stop) = stopper();
    if held {
        stopper.hold();
    }
    let (sender, answers) = mpsc::unbounded_channel();
    let (done, begun) = oneshot::channel();
    account.command(Command::Messages(MessagesCommand {
        room: account.room,
        rows,
        act,
        confirmed: false,
        stop,
        answers: sender,
        done,
    }));
    account.answer(begun).await?;
    Ok(Run { stopper, answers })
}

/// Which messages the reactions that were sent name.
async fn reacted(account: &Account) -> Vec<Value> {
    let sent = seen(account, REACTIONS).await;
    let named = |(_, content): &(String, Value)| content["m.relates_to"]["event_id"].clone();
    sent.iter().map(named).collect()
}

/// Reactions go out in the messages' order, none while they are paused, and
/// none after a cancel. A message that is not there is answered for, and
/// the others are reacted to.
#[tokio::test(flavor = "multi_thread")]
async fn reactions_go_out_in_order_pause_and_stop() {
    let (mut account, _queue) = start_with("several-react", Options::default()).await;
    let send_as = acct(&account);
    let rows = vec![
        row(&account, "a text"),
        RowKey(u64::MAX),
        row(&account, "another's"),
    ];
    let act = react(&account, true, send_as);
    let mut run = begin(&mut account, act, rows, true).await.expect("begins");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(reacted(&account).await, [] as [Value; 0], "it is paused");
    run.stopper.go_on();
    assert_eq!(
        run.rest().await,
        [(0, Ok(())), (1, Err(Failure::NoSuchMessage)), (2, Ok(()))]
    );
    assert_eq!(
        reacted(&account).await,
        [json!("$text:hs.test"), json!("$other:hs.test")]
    );
    let sent = requests(&account, REACTIONS, 2).await;
    assert_eq!(sent[0].1["m.relates_to"]["key"], "+");

    let rows = vec![row(&account, "an emote"), row(&account, "a notice")];
    let act = react(&account, true, send_as);
    let mut run = begin(&mut account, act, rows, true).await.expect("begins");
    run.stopper.stop();
    let stopped = Err(Failure::Stopped);
    assert_eq!(run.rest().await, [(0, stopped), (1, stopped)]);
    assert_eq!(reacted(&account).await.len(), 2, "nothing more was sent");
    account.stop().await;
}

/// A message the account reacted to meanwhile gets no second reaction, and
/// one is taken back by redacting the reaction, not the message.
#[tokio::test(flavor = "multi_thread")]
async fn a_reaction_is_sent_once_and_taken_back() {
    let (mut account, queue) = start_with("several-back", Options::default()).await;
    let send_as = acct(&account);
    let rows = vec![row(&account, "a text"), row(&account, "another's")];
    queue.push(json!({
        "pos": "3",
        "rooms": { ROOM: { "timeline": [{
            "type": "m.reaction",
            "event_id": "$mine:hs.test",
            "sender": "@alice:hs.test",
            "origin_server_ts": 2_000,
            "content": { "m.relates_to": {
                "rel_type": "m.annotation",
                "event_id": "$text:hs.test",
                "key": "+",
            } },
        }] } },
    }));
    let first = rows[0];
    account
        .until(|account| {
            let row = account.rows.iter().find(|row| row.key == first);
            row.is_some_and(|row| row.reactions.iter().any(|r| r.own))
        })
        .await;
    let act = react(&account, true, send_as);
    let mut run = begin(&mut account, act, rows.clone(), false)
        .await
        .expect("begins");
    assert_eq!(run.rest().await, [(0, Ok(())), (1, Ok(()))]);
    assert_eq!(reacted(&account).await, [json!("$other:hs.test")]);

    let act = react(&account, false, send_as);
    let mut run = begin(&mut account, act, vec![first], false)
        .await
        .expect("begins");
    assert_eq!(run.rest().await, [(0, Ok(()))]);
    let redacted = seen(&account, "/redact/").await;
    assert_eq!(redacted.len(), 1);
    let path = &redacted[0].0;
    assert!(path.contains("/redact/$mine:hs.test/"), "{path}");
    account.stop().await;
}

/// Where the room asks which account sends, nothing goes out before the
/// user has said so, and all of them go out then.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_that_asks_for_the_account_is_asked_once() {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let value = |key: &String| match key.as_str() {
                "writing.composer.confirm_send" => Some(json!("always")),
                "writing.composer.read_only" => Some(json!(false)),
                _ => None,
            };
            let answer = lookup.keys.iter().map(value).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (mut account, _queue) = start_with("several-confirm", options).await;
    let send_as = acct(&account);
    let rows = vec![row(&account, "a text"), row(&account, "another's")];
    let act = react(&account, true, send_as);
    let refused = begin(&mut account, act, rows.clone(), false).await;
    assert!(matches!(refused, Err(SendError::ConfirmSend)));
    assert_eq!(reacted(&account).await, [] as [Value; 0]);
    let sure = SendAs {
        confirmed_for: Some(send_as.acct),
        ..send_as
    };
    let act = react(&account, true, sure);
    let mut run = begin(&mut account, act, rows, false).await.expect("begins");
    assert_eq!(run.rest().await, [(0, Ok(())), (1, Ok(()))]);
    account.stop().await;
}

/// A room that is made read-only while the reactions are paused gets none
/// of them once they go on.
#[tokio::test(flavor = "multi_thread")]
async fn a_room_made_read_only_meanwhile_gets_nothing() {
    let read_only = Arc::new(AtomicBool::new(false));
    let (route, mut asked) = RoomSettingsLookups::channel();
    let now = Arc::clone(&read_only);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let value = |key: &String| match key.as_str() {
                "writing.composer.confirm_send" => Some(json!("never")),
                "writing.composer.read_only" => Some(json!(now.load(Ordering::SeqCst))),
                _ => None,
            };
            let answer = lookup.keys.iter().map(value).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (mut account, _queue) = start_with("several-read-only", options).await;
    let rows = vec![row(&account, "a text"), row(&account, "another's")];
    let act = react(&account, true, acct(&account));
    let mut run = begin(&mut account, act, rows, true).await.expect("begins");
    read_only.store(true, Ordering::SeqCst);
    run.stopper.go_on();
    let answers = run.rest().await;
    assert_eq!(answers.len(), 2);
    let refused =
        |answer: &(usize, Result<(), Failure>)| matches!(answer.1, Err(Failure::HeldBack(_)));
    assert!(answers.iter().all(refused), "{answers:?}");
    assert_eq!(reacted(&account).await, [] as [Value; 0]);
    account.stop().await;
}

/// What is done to several messages of a thread follows the thread's own
/// setting, when it begins and before each request, and not the room's.
#[tokio::test(flavor = "multi_thread")]
async fn a_threads_messages_follow_the_threads_setting() {
    let in_thread = Arc::new(AtomicBool::new(false));
    let (route, mut asked) = RoomSettingsLookups::channel();
    let now = Arc::clone(&in_thread);
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            // Of the room and its threads, one is read-only.
            let reads = lookup.facts.thread == now.load(Ordering::SeqCst);
            let value = |key: &String| match key.as_str() {
                "writing.composer.confirm_send" => Some(json!("never")),
                "writing.composer.read_only" => Some(json!(reads)),
                _ => None,
            };
            let answer = lookup.keys.iter().map(value).collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    let options = Options {
        room_settings: Some(route),
        ..Options::default()
    };
    let (mut account, _queue) = start_with("several-in-thread", options).await;
    let _thread = open_thread(&mut account).await;
    let rows: Vec<RowKey> = ["first reply", "second reply"]
        .iter()
        .filter_map(|text| reply(&account, text))
        .collect();
    let send_as = acct(&account);
    let adds = react(&account, true, send_as);
    let mut run = begin(&mut account, adds, rows.clone(), false)
        .await
        .expect("the thread is not read-only");
    assert_eq!(run.rest().await, [(0, Ok(())), (1, Ok(()))]);

    let takes_back = react(&account, false, send_as);
    let mut run = begin(&mut account, takes_back, rows.clone(), true)
        .await
        .expect("begins");
    in_thread.store(true, Ordering::SeqCst);
    run.stopper.go_on();
    let answers = run.rest().await;
    let held =
        |answer: &(usize, Result<(), Failure>)| matches!(answer.1, Err(Failure::HeldBack(_)));
    assert!(
        answers.len() == 2 && answers.iter().all(held),
        "{answers:?}"
    );
    let again = react(&account, true, send_as);
    let refused = begin(&mut account, again, rows, false).await;
    assert!(refused.is_err(), "nothing begins there now");
    account.stop().await;
}

/// An account that stops ends the work: nothing more is sent, and whoever
/// waits for the answers is told that none will come.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_account_ends_the_work() {
    let (mut account, _queue) = start_with("several-gone", Options::default()).await;
    let rows = vec![row(&account, "a text"), row(&account, "another's")];
    let act = react(&account, true, acct(&account));
    let mut run = begin(&mut account, act, rows, true).await.expect("begins");
    account.stop().await;
    run.stopper.go_on();
    assert_eq!(run.next().await, None);
}

/// Each message is reported with the one reason, and one that the homeserver
/// refuses does not keep the next from being reported.
#[tokio::test(flavor = "multi_thread")]
async fn each_message_is_reported() {
    let (mut account, _queue) = start_with("several-report", Options::default()).await;
    for (event, status, body) in [
        (
            "text",
            403,
            json!({ "errcode": "M_FORBIDDEN", "error": "no" }),
        ),
        ("other", 200, json!({})),
    ] {
        Mock::given(method("POST"))
            .and(path_regex(format!("/report/.*{event}")))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(account.server.server())
            .await;
    }
    let rows = vec![row(&account, "a text"), row(&account, "another's")];
    let act = MessagesAct::Report {
        reason: "spam".to_owned(),
    };
    let mut run = begin(&mut account, act, rows, false).await.expect("begins");
    let answers = run.rest().await;
    assert!(matches!(answers[0], (0, Err(_))), "{answers:?}");
    assert_eq!(answers[1], (1, Ok(())));
    let sent = seen(&account, "/report/").await;
    let reasons: Vec<_> = sent.iter().map(|(_, body)| &body["reason"]).collect();
    assert_eq!(reasons, ["spam", "spam"]);
    account.stop().await;
}

/// Several messages are pinned with one change of the room's list, after
/// what it holds.
#[tokio::test(flavor = "multi_thread")]
async fn several_are_pinned_in_one_change() {
    let (mut account, _queue) = start_with("several-pins", Options::default()).await;
    Mock::given(method("GET"))
        .and(path_regex(r"/state/m\.room\.pinned_events"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "pinned": ["$emote:hs.test"] })),
        )
        .mount(account.server.server())
        .await;
    account
        .server
        .mock_set_room_pinned_events()
        .ignore_access_token()
        .ok(owned_event_id!("$set:hs.test"))
        .mount()
        .await;
    let rows = ["a text", "an emote", "another's"].map(|text| row(&account, text));
    let (done, answer) = pin_reply();
    account.command(Command::Pins(PinCommand::Pin {
        room: account.room,
        rows: rows.to_vec(),
        confirmed: false,
        done,
    }));
    let outcome = account.answer(answer).await;
    assert!(matches!(outcome, Ok(PinChange::Changed)), "{outcome:?}");
    let sent = seen(&account, "/state/m.room.pinned_events").await;
    let lists: Vec<_> = sent.iter().filter(|(_, body)| !body.is_null()).collect();
    assert_eq!(lists.len(), 1);
    assert_eq!(
        lists[0].1["pinned"],
        json!(["$emote:hs.test", "$text:hs.test", "$other:hs.test"])
    );
    account.stop().await;
}
