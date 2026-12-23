// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of answering an invitation, leaving a room and withdrawing a
//! request to join (`kyubi_matrix::account::membership`, D280, D281)
//! against matrix-sdk's `MatrixMockServer`: each ask sends the one request
//! it is for, an ask the account's membership does not fit sends nothing,
//! a leave is asked about first, and no room is ever left because another
//! room's creator named it as its predecessor (B220).

use kyubi_core::membership::{LeaveNotice, Return};
use kyubi_matrix::account::links::join_listed;
use kyubi_matrix::account::membership::{
    ChangeMembership, MembershipAsk, MembershipChange, MembershipError, MembershipOutcome,
    invitation, membership_reply, run,
};
use kyubi_matrix::account::moderation::{Failure, Stop, Way, stopper};
use kyubi_matrix::account::read_only::ReadOnly;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnyStrippedStateEvent;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevelsEventContent;
use matrix_sdk::ruma::room::JoinRule;
use matrix_sdk::ruma::room_version_rules::AuthorizationRules;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, RoomVersionId, UserId, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, KnockedRoomBuilder};
use serde_json::{Value, json};

const ROOM: &str = "!room:a.example";
const PRIVATE: &str = "!private:a.example";

fn id(room: &str) -> &RoomId {
    <&RoomId>::try_from(room).expect("room ID")
}

/// The one who invites.
fn ada() -> &'static UserId {
    user_id!("@ada:a.example")
}

/// A server on which every room can be joined and left, and its client.
async fn account() -> (MatrixMockServer, Client) {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server.mock_room_state_encryption().plain().mount().await;
    server.mock_room_leave().ok(id(ROOM)).mount().await;
    (server, client)
}

/// The rooms the server was asked to join or leave, in order, each with
/// the request's last word.
async fn sent(server: &MatrixMockServer) -> Vec<(String, String)> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|request| {
            let path = request.url.path().to_owned();
            let (rest, last) = path.rsplit_once('/')?;
            let (_, room) = rest.rsplit_once('/')?;
            ["join", "leave"].contains(&last).then(|| {
                (
                    last.to_owned(),
                    room.replace("%21", "!").replace("%3A", ":"),
                )
            })
        })
        .collect()
}

fn request(word: &str, room: &str) -> (String, String) {
    (word.to_owned(), room.to_owned())
}

/// Asks `ask` about `room`, as the actor would.
async fn ask(
    client: &Client,
    keys: &Keys,
    room: &str,
    ask: MembershipAsk,
    confirmed: bool,
) -> MembershipOutcome {
    let (done, answer) = membership_reply();
    let command = ChangeMembership {
        room: keys.room(id(room)),
        ask,
        confirmed,
        stop: None,
        done,
    };
    run(client, keys, command).await;
    answer.await.expect("an answer")
}

/// Joins the account to `room` with `states` beside its own membership.
async fn joined(
    server: &MatrixMockServer,
    client: &Client,
    room: &str,
    states: impl FnOnce(&EventFactory, JoinedRoomBuilder) -> JoinedRoomBuilder,
) {
    let user = client.user_id().expect("logged in");
    let factory = EventFactory::new().sender(user);
    let builder = JoinedRoomBuilder::new(id(room)).add_state_event(factory.member(user));
    server.sync_room(client, states(&factory, builder)).await;
}

/// Invites the account to `room`, with `more` beside the invitation.
async fn invited(server: &MatrixMockServer, client: &Client, room: &str, more: &[Value]) {
    let user = client.user_id().expect("logged in");
    let mut builder = InvitedRoomBuilder::new(id(room));
    let own = json!({
        "type": "m.room.member",
        "state_key": user,
        "sender": ada(),
        "content": { "membership": "invite", "reason": "  Come and see " },
    });
    let inviter = json!({
        "type": "m.room.member",
        "state_key": ada(),
        "sender": ada(),
        "content": { "membership": "join", "displayname": "Ada" },
    });
    for event in [own, inviter].iter().chain(more) {
        let event: Raw<AnyStrippedStateEvent> = Raw::new(event).expect("an event").cast_unchecked();
        builder = builder.add_state_event(event);
    }
    server.sync_room(client, builder).await;
}

/// A create event that names `predecessor` as the room before it.
fn create(predecessor: &str) -> Value {
    json!({
        "type": "m.room.create",
        "state_key": "",
        "sender": ada(),
        "content": {
            "creator": ada(),
            "room_version": "10",
            "predecessor": { "room_id": predecessor, "event_id": "$last" },
        },
    })
}

/// An invitation says who sent it and why, and accepting it joins that
/// room. An ask that no longer fits then sends nothing.
#[tokio::test]
async fn an_invitation_is_read_and_accepted() {
    let (server, client) = account().await;
    let keys = Keys::default();
    invited(&server, &client, ROOM, &[]).await;
    let room = keys.room(id(ROOM));
    let read = invitation(&client, &keys, room).await.expect("invited");
    assert_eq!(read.inviter.name, "Ada");
    assert_eq!(read.inviter.id.as_deref(), Some(ada().as_str()));
    assert_eq!(read.reason.as_deref(), Some("Come and see"));
    assert!(!read.space);
    assert_eq!(sent(&server).await, []);

    server.mock_room_join(id(ROOM)).ok().mount().await;
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Accept, false).await,
        Ok(MembershipChange::Joined { space: false })
    );
    assert_eq!(sent(&server).await, [request("join", ROOM)]);
    assert!(invitation(&client, &keys, room).await.is_none());
    for late in [MembershipAsk::Accept, MembershipAsk::Decline] {
        assert_eq!(
            ask(&client, &keys, ROOM, late, false).await,
            Err(MembershipError::NotInvited)
        );
    }
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Withdraw, false).await,
        Err(MembershipError::NotKnocked)
    );
    assert_eq!(sent(&server).await.len(), 1, "nothing more was sent");
}

/// Declining leaves the invited room and no other: not a room the inviter
/// named as its predecessor, which the account is in, and not for ever
/// where they named the room itself.
#[tokio::test]
async fn declining_follows_no_predecessor() {
    for predecessor in [PRIVATE, ROOM] {
        let (server, client) = account().await;
        let keys = Keys::default();
        joined(&server, &client, PRIVATE, |f, room| {
            room.add_state_event(f.create(ada(), RoomVersionId::V10))
        })
        .await;
        invited(&server, &client, ROOM, &[create(predecessor)]).await;
        assert_eq!(
            ask(&client, &keys, ROOM, MembershipAsk::Decline, false).await,
            Ok(MembershipChange::Left)
        );
        assert_eq!(sent(&server).await, [request("leave", ROOM)]);
    }
}

/// Leaving is asked about first, and only the confirmed ask is sent. The
/// question says that the account is the room's last administrator, and how
/// it can come back.
#[tokio::test]
async fn leaving_asks_first() {
    let (server, client) = account().await;
    let user = client.user_id().expect("logged in").to_owned();
    let keys = Keys::default();
    joined(&server, &client, ROOM, |f, room| {
        room.add_state_event(f.create(&user, RoomVersionId::V10))
            .add_state_event(f.room_join_rules(JoinRule::Invite))
    })
    .await;
    let factory = EventFactory::new().room(id(ROOM));
    server
        .mock_get_members()
        .ok(vec![
            factory.member(&user).into_raw(),
            factory.member(ada()).into_raw(),
        ])
        .mount()
        .await;
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Leave, false).await,
        Ok(MembershipChange::Asks {
            notice: LeaveNotice {
                again: Return::ByInvitation,
                empties: false,
                last_manager: true,
            },
            members_known: true,
        })
    );
    assert_eq!(sent(&server).await, [], "the question sends nothing");
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Leave, true).await,
        Ok(MembershipChange::Left)
    );
    assert_eq!(sent(&server).await, [request("leave", ROOM)]);
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Leave, true).await,
        Err(MembershipError::NotJoined)
    );
}

/// Where the members cannot be read, the question says so, and warns of
/// nothing it does not know.
#[tokio::test]
async fn a_question_says_that_the_members_are_unknown() {
    let (server, client) = account().await;
    let keys = Keys::default();
    joined(&server, &client, ROOM, |f, room| {
        room.add_state_event(f.create(ada(), RoomVersionId::V10))
    })
    .await;
    server.mock_get_members().error500().mount().await;
    let answer = ask(&client, &keys, ROOM, MembershipAsk::Leave, false).await;
    let Ok(MembershipChange::Asks {
        notice,
        members_known,
    }) = answer
    else {
        panic!("a question: {answer:?}");
    };
    assert!(!members_known);
    assert!(!notice.empties && !notice.last_manager);
}

/// A joined room is left alone where its creator named another room the
/// account is in as its predecessor, and where the client holds no create
/// event that could say.
#[tokio::test]
async fn leaving_follows_no_predecessor() {
    for names_one in [true, false] {
        let (server, client) = account().await;
        let keys = Keys::default();
        joined(&server, &client, PRIVATE, |f, room| {
            room.add_state_event(f.create(ada(), RoomVersionId::V10))
        })
        .await;
        joined(&server, &client, ROOM, |f, room| {
            if names_one {
                room.add_state_event(f.create(ada(), RoomVersionId::V10).predecessor(id(PRIVATE)))
            } else {
                room
            }
        })
        .await;
        assert_eq!(
            ask(&client, &keys, ROOM, MembershipAsk::Leave, true).await,
            Ok(MembershipChange::Left)
        );
        assert_eq!(sent(&server).await, [request("leave", ROOM)]);
    }
}

/// In a room version whose creators have unlimited power, an administrator
/// owns the room only from power level 150 up, as the SDK judges a space's
/// rooms, so the question warns only when the last such one leaves.
#[tokio::test]
async fn owners_of_a_newer_room_need_more_power() {
    // The account's power, that of the other member, whether that member
    // created the room, and whether the account is its last owner.
    for (own, other, created, last) in [
        (150, 100, false, true),
        (150, 150, false, false),
        (150, 0, true, false),
        (100, 0, false, false),
    ] {
        let (server, client) = account().await;
        let user = client.user_id().expect("logged in").to_owned();
        let keys = Keys::default();
        let creator = if created {
            ada()
        } else {
            user_id!("@gone:a.example")
        };
        joined(&server, &client, ROOM, |f, room| {
            let mut levels = RoomPowerLevelsEventContent::new(&AuthorizationRules::V12);
            levels.users = [(user.clone(), own.into())].into();
            if !created {
                levels.users.insert(ada().to_owned(), other.into());
            }
            let levels = f.event(levels).state_key("");
            room.add_state_event(f.create(creator, RoomVersionId::V12).sender(creator))
                .add_state_event(levels)
        })
        .await;
        let factory = EventFactory::new().room(id(ROOM));
        server
            .mock_get_members()
            .ok(vec![
                factory.member(&user).into_raw(),
                factory.member(ada()).into_raw(),
            ])
            .mount()
            .await;
        let answer = ask(&client, &keys, ROOM, MembershipAsk::Leave, false).await;
        let Ok(MembershipChange::Asks { notice, .. }) = answer else {
            panic!("a question: {answer:?}");
        };
        assert_eq!(
            notice.last_manager, last,
            "own {own}, other {other}, created {created}"
        );
    }
}

/// The SDK's join answers with an error when what follows it fails, here
/// marking a direct chat. The account is in the room, and is told so.
#[tokio::test]
async fn a_join_that_succeeded_is_never_told_as_refused() {
    let (server, client) = account().await;
    let user = client.user_id().expect("logged in").to_owned();
    let keys = Keys::default();
    server.mock_room_join(id(ROOM)).ok().mount().await;
    let direct = json!({
        "type": "m.room.member",
        "state_key": user,
        "sender": ada(),
        "content": { "membership": "invite", "is_direct": true },
    });
    invited(&server, &client, ROOM, &[direct]).await;
    // The server has no endpoint for account data, so the SDK's answer to
    // the join is an error.
    let _error = client
        .join_room_by_id(id(ROOM))
        .await
        .expect_err("the direct chat cannot be marked");

    let (server, client) = account().await;
    server.mock_room_join(id(ROOM)).ok().mount().await;
    let direct = json!({
        "type": "m.room.member",
        "state_key": client.user_id().expect("logged in"),
        "sender": ada(),
        "content": { "membership": "invite", "is_direct": true },
    });
    invited(&server, &client, ROOM, &[direct]).await;
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Accept, false).await,
        Ok(MembershipChange::Joined { space: false })
    );
}

/// A fault of the server's own does not say whether it did what was asked.
#[tokio::test]
async fn a_server_fault_is_not_a_refusal() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server.mock_room_state_encryption().plain().mount().await;
    server
        .mock_room_leave()
        .respond_with(ResponseTemplate::new(500).set_body_json(json!({
            "errcode": "M_UNKNOWN",
            "error": "a fault",
        })))
        .mount()
        .await;
    let keys = Keys::default();
    invited(&server, &client, ROOM, &[]).await;
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Decline, false).await,
        Err(MembershipError::Unclear)
    );
}

/// A server that does not let the account leave says that it is not in the
/// room, which counts as left whichever way the request went; any other
/// refusal does not.
#[tokio::test]
async fn a_forbidden_leave_counts_as_left() {
    for names_one in [true, false] {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server.mock_room_state_encryption().plain().mount().await;
        let keys = Keys::default();
        joined(&server, &client, ROOM, |f, room| {
            let create = f.create(ada(), RoomVersionId::V10);
            room.add_state_event(if names_one {
                create.predecessor(id(PRIVATE))
            } else {
                create
            })
        })
        .await;
        {
            let _limited = server
                .mock_room_leave()
                .error_too_large()
                .mount_as_scoped()
                .await;
            assert_eq!(
                ask(&client, &keys, ROOM, MembershipAsk::Leave, true).await,
                Err(MembershipError::Refused)
            );
        }
        server.mock_room_leave().forbidden().mount().await;
        assert_eq!(
            ask(&client, &keys, ROOM, MembershipAsk::Leave, true).await,
            Ok(MembershipChange::Left)
        );
    }
}

/// A request to join is withdrawn, and a room the account never had is
/// refused.
#[tokio::test]
async fn a_request_to_join_is_withdrawn() {
    let (server, client) = account().await;
    let user = client.user_id().expect("logged in").to_owned();
    let keys = Keys::default();
    let factory = EventFactory::new().room(id(ROOM)).sender(&user);
    server
        .sync_room(
            &client,
            KnockedRoomBuilder::new(id(ROOM))
                .add_state_event(factory.member(&user).membership(MembershipState::Knock)),
        )
        .await;
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Accept, false).await,
        Err(MembershipError::NotInvited)
    );
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Withdraw, false).await,
        Ok(MembershipChange::Left)
    );
    assert_eq!(sent(&server).await, [request("leave", ROOM)]);
    assert_eq!(
        ask(&client, &keys, PRIVATE, MembershipAsk::Leave, true).await,
        Err(MembershipError::UnknownRoom)
    );
}

/// Answers the first request with a pause and the rest with `body`.
async fn pauses_once(server: &MatrixMockServer, method: &str, path: &str, body: Value) {
    let limit = ResponseTemplate::new(429).set_body_json(json!({
        "errcode": "M_LIMIT_EXCEEDED", "error": "slow down", "retry_after_ms": 1,
    }));
    for (answer, times) in [
        (limit, Some(1)),
        (ResponseTemplate::new(200).set_body_json(body), None),
    ] {
        let mock = Mock::given(matchers::method(method))
            .and(matchers::path_regex(path))
            .respond_with(answer);
        match times {
            Some(times) => mock.up_to_n_times(times),
            None => mock,
        }
        .mount(server.server())
        .await;
    }
}

/// A room left as one of a list (D681) is left with the one request, sent
/// again after the pause the homeserver wants, of which the view hears; and
/// not at all once the user has cancelled.
#[tokio::test]
async fn a_room_of_a_list_is_left_in_turn() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let keys = Keys::default();
    joined(&server, &client, ROOM, |f, room| {
        room.add_state_event(f.create(ada(), RoomVersionId::V10))
    })
    .await;
    pauses_once(&server, "POST", "/leave$", json!({})).await;
    let (mut stopper, stop) = stopper();
    let mut ways = stopper.ways().expect("asked for once");
    let leave = async |stop: Stop| {
        let (done, answer) = membership_reply();
        let command = ChangeMembership {
            room: keys.room(id(ROOM)),
            ask: MembershipAsk::Leave,
            confirmed: true,
            stop: Some(stop),
            done,
        };
        run(&client, &keys, command).await;
        answer.await.expect("an answer")
    };
    assert_eq!(leave(stop.step(3)).await, Ok(MembershipChange::Left));
    for way in [Way::Out, Way::PutOff, Way::Out] {
        assert_eq!(ways.recv().await, Some((3, way)));
    }
    let before = sent(&server).await;
    assert_eq!(before, [request("leave", ROOM), request("leave", ROOM)]);
    stopper.stop();
    assert_eq!(leave(stop).await, Err(MembershipError::Stopped));
    assert_eq!(sent(&server).await, before);
}

/// So is a room joined by its address, over the servers named for it.
#[tokio::test]
async fn a_room_of_a_list_is_joined_in_turn() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let keys = Keys::default();
    let gate = ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None);
    pauses_once(&server, "POST", "/join/", json!({ "room_id": ROOM })).await;
    let (mut stopper, stop) = stopper();
    let mut ways = stopper.ways().expect("asked for once");
    let href = "https://matrix.to/#/!room:a.example?via=b.example";
    assert_eq!(
        join_listed(&client, &keys, &gate, href, &stop).await,
        Ok(())
    );
    for way in [Way::Out, Way::PutOff, Way::Out] {
        assert_eq!(ways.recv().await, Some((0, way)));
    }
    let requests = server.server().received_requests().await.expect("kept");
    let joins: Vec<_> = requests
        .iter()
        .filter(|request| request.url.path().contains("/join/"))
        .collect();
    assert_eq!(joins.len(), 2);
    assert!(
        joins
            .iter()
            .all(|r| r.url.query().is_some_and(|q| q.contains("b.example")))
    );
    let nowhere = "https://matrix.to/#/@ada:a.example";
    assert_eq!(
        join_listed(&client, &keys, &gate, nowhere, &stop).await,
        Err(Failure::UnknownRoom)
    );
}
