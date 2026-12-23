// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! No account invites another of the user's accounts, or starts a direct
//! chat with one, before the user agreed to that
//! ([D821](../../../docs/architecture.md#decision-records)): each command
//! that could, against `MatrixMockServer`. What a batch of the member list
//! does is in `moderation.rs`. Every user ID is synthetic.

use kyubi_matrix::account::actor::{AccountHandle as _, Command, Options};
use kyubi_matrix::account::crypto::{CryptoError, InviteKey, Invitee};
use kyubi_matrix::account::links::{LinkCommand, LinkTarget};
use kyubi_matrix::account::members::{ChatError, MembersCommand};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::reach::{OwnAsked, ReachStep};
use kyubi_matrix::account::rows::UserKey;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::{UserId, user_id};
use matrix_sdk::test_utils::wiremock::matchers::path_regex;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;
use tokio::sync::oneshot;

use crate::actor_timelines::Account;

/// The user's other account, of another profile.
fn other() -> &'static UserId {
    user_id!("@bob:hs.test")
}

/// An account with a room, on a homeserver that refuses `refused`
/// invitations before it takes one.
async fn account(name: &str, refused: u64) -> (Account, OwnUsers) {
    let own = OwnUsers::new();
    own.record(AcctId::new_random(), "another", other());
    let options = Options {
        own_users: Some(own.profile("default")),
        ..Options::default()
    };
    let account = Account::start_with(name, 1, 1, options).await;
    let server = account.server.server();
    let answer = |status| ResponseTemplate::new(status).set_body_json(json!({}));
    let invites = || Mock::given(path_regex(r"^/_matrix/client/v3/rooms/.*/invite$"));
    if refused > 0 {
        invites()
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({
                "errcode": "M_FORBIDDEN", "error": "no"
            })))
            .up_to_n_times(refused)
            .with_priority(1)
            .mount(server)
            .await;
    }
    invites().respond_with(answer(200)).mount(server).await;
    account
        .server
        .mock_room_state_encryption()
        .ignore_access_token()
        .plain()
        .mount()
        .await;
    (account, own)
}

/// How many requests name the other account.
async fn named(account: &Account) -> usize {
    let requests = account.server.server().received_requests().await;
    let holds = |text: &str| text.contains("@bob") || text.contains("%40bob");
    requests
        .expect("recorded")
        .iter()
        .filter(|r| holds(r.url.path()) || holds(&String::from_utf8_lossy(&r.body)))
        .count()
}

async fn invite(account: &mut Account, own: Option<OwnAsked>) -> Result<(), CryptoError> {
    let (done, answer) = oneshot::channel();
    account.command(Command::Invite {
        room: account.room,
        user: Invitee(other().to_owned()),
        reason: None,
        own,
        done,
    });
    account.answer(answer).await
}

fn asked<T: std::fmt::Debug>(outcome: Result<T, CryptoError>) -> OwnAsked {
    match outcome {
        Err(CryptoError::AsksOwn(asked)) => asked,
        other => unreachable!("asked about first: {other:?}"),
    }
}

/// The invite dialog's command.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_waits_for_the_yes() {
    let (mut account, _own) = account("own-invite", 0).await;
    let question = asked(invite(&mut account, None).await);
    assert!(!question.unread());
    assert_eq!(named(&account).await, 0, "no request names the other");
    // A yes to something else is none.
    let chat = OwnAsked::new(
        account.handle.acct(),
        question.user(),
        ReachStep::DirectChat,
        false,
    );
    assert_eq!(asked(invite(&mut account, Some(chat)).await), question);
    assert_eq!(named(&account).await, 0);

    invite(&mut account, Some(question)).await.expect("it goes");
    assert_eq!(account.asked("/invite").await, 1);
    // The yes served one command.
    assert_eq!(asked(invite(&mut account, None).await), question);
    assert_eq!(account.asked("/invite").await, 1);
    account.stop().await;
}

/// A failed invitation keeps the yes, for another try of the same person in
/// the same room, and one whose person became the user's own since is held
/// back and kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_invitation_keeps_the_yes() {
    let (mut account, own) = account("own-invite-again", 2).await;
    let failed = |outcome| -> InviteKey {
        match outcome {
            Err(CryptoError::InviteFailed(key)) => key,
            other => unreachable!("it fails: {other:?}"),
        }
    };
    let question = asked(invite(&mut account, None).await);
    let key = failed(invite(&mut account, Some(question)).await);
    let (done, answer) = oneshot::channel();
    account.command(Command::RetryInvite { invite: key, done });
    let key = failed(account.answer(answer).await);
    let (done, answer) = oneshot::channel();
    account.command(Command::InviteWithoutHistory { invite: key, done });
    account.answer(answer).await.expect("it goes");
    assert_eq!(account.asked("/invite").await, 3);

    let invites = Mock::given(path_regex(r"^/_matrix/client/v3/rooms/.*/invite$"));
    invites
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "no" })),
        )
        .up_to_n_times(1)
        .with_priority(1)
        .mount(account.server.server())
        .await;
    let carol = user_id!("@carol:hs.test");
    let (done, answer) = oneshot::channel();
    account.command(Command::Invite {
        room: account.room,
        user: Invitee(carol.to_owned()),
        reason: None,
        own: None,
        done,
    });
    let key = failed(account.answer(answer).await);
    own.record(AcctId::new_random(), "default", carol);
    let (done, answer) = oneshot::channel();
    account.command(Command::RetryInvite { invite: key, done });
    let _held = asked(account.answer(answer).await);
    assert_eq!(account.asked("/invite").await, 4, "no other request");
    account.stop().await;
}

/// A link to the other account, from a message, the room dialog or a
/// command.
#[tokio::test(flavor = "multi_thread")]
async fn a_linked_chat_waits_for_the_yes() {
    let (mut account, _own) = account("own-link", 0).await;
    account
        .server
        .mock_create_room()
        .ignore_access_token()
        .ok()
        .mount()
        .await;
    let mut question = None;
    // Before a question, and with a yes to a new chat alone.
    for (confirmed, own) in [(false, None), (true, None)] {
        let (done, answer) = oneshot::channel();
        account.command(open(confirmed, own, done));
        match account.answer(answer).await {
            Ok(LinkTarget::AskChat { own: Some(asked) }) => question = Some(asked),
            other => unreachable!("asked about first: {other:?}"),
        }
    }
    assert_eq!(named(&account).await, 0, "no request names the other");
    let (done, answer) = oneshot::channel();
    account.command(open(true, question, done));
    let _made = account.answer(answer).await;
    assert_eq!(account.asked("/createRoom").await, 1);
    account.stop().await;
}

fn open(
    confirmed: bool,
    own: Option<OwnAsked>,
    done: oneshot::Sender<kyubi_matrix::account::links::LinkOutcome>,
) -> Command {
    Command::Links(LinkCommand::Open {
        href: "https://matrix.to/#/@bob:hs.test".into(),
        confirmed,
        reason: None,
        own,
        done,
    })
}

/// The member list, a person's view and a file's sender.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_chat_waits_for_the_yes() {
    let (mut account, _own) = account("own-member", 0).await;
    account
        .server
        .mock_create_room()
        .ignore_access_token()
        .ok()
        .mount()
        .await;
    // Any command that names the user gives their key.
    let member: UserKey = asked(invite(&mut account, None).await).user();
    let question = |outcome| match outcome {
        Err(ChatError::NoChat(Some(asked))) => asked,
        other => unreachable!("asked about first: {other:?}"),
    };
    let (done, answer) = oneshot::channel();
    account.command(Command::Members(MembersCommand::OpenChat { member, done }));
    let first = question(account.answer(answer).await);
    let (done, answer) = oneshot::channel();
    account.command(Command::Members(MembersCommand::StartChat {
        member,
        own: None,
        done,
    }));
    assert_eq!(question(account.answer(answer).await), first);
    assert_eq!(named(&account).await, 0, "no request names the other");
    let (done, answer) = oneshot::channel();
    account.command(Command::Members(MembersCommand::StartChat {
        member,
        own: Some(first),
        done,
    }));
    let _made = account.answer(answer).await;
    assert_eq!(account.asked("/createRoom").await, 1);
    account.stop().await;
}
