// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of answering an invitation, leaving a room and withdrawing a
//! request to join (`kyubi_matrix::account::membership`, D280 to D282)
//! against matrix-sdk's `MatrixMockServer`: each ask sends the one request
//! it is for, an ask the account's membership does not fit sends nothing,
//! a leave is asked about first, and no room is ever left because another
//! room's creator named it as its predecessor (B220).

use std::time::Duration;

use kyubi_core::membership::{LeaveNotice, Return, Words};
use kyubi_core::person::Cause;
use kyubi_matrix::account::SendTo;
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::crypto::watch_identities;
use kyubi_matrix::account::links::join_listed;
use kyubi_matrix::account::members;
use kyubi_matrix::account::membership::{
    ChangeMembership, InCommon, MembershipAsk, MembershipChange, MembershipError,
    MembershipOutcome, invitation, membership_reply, run, shown, shown_name,
};
use kyubi_matrix::account::moderation::{Failure, Stop, Way, stopper};
use kyubi_matrix::account::person::{People, PersonCommand, PersonEvent, PersonIn, Verified};
use kyubi_matrix::account::read_only::ReadOnly;
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::reason::Reason;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::events::AnyStrippedStateEvent;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::events::room::power_levels::RoomPowerLevelsEventContent;
use matrix_sdk::ruma::room::JoinRule;
use matrix_sdk::ruma::room_version_rules::AuthorizationRules;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, RoomVersionId, UserId, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate, matchers};
use matrix_sdk::{Client, RoomState};
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, KnockedRoomBuilder, LeftRoomBuilder};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::person::{cross_sign, learn_changes};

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
    ask_why(client, keys, room, ask, confirmed, None).await
}

/// As [`ask`], with the reason the user typed.
async fn ask_why(
    client: &Client,
    keys: &Keys,
    room: &str,
    ask: MembershipAsk,
    confirmed: bool,
    why: Option<&str>,
) -> MembershipOutcome {
    let (done, answer) = membership_reply();
    let command = ChangeMembership {
        room: keys.room(id(room)),
        ask,
        confirmed,
        stop: None,
        reason: why.and_then(Reason::given),
        done,
    };
    run(client, keys, command, |_| {}).await;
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
    invited_by(server, client, ada(), room, more).await;
}

/// As [`invited`], by `sender`.
async fn invited_by(
    server: &MatrixMockServer,
    client: &Client,
    sender: &UserId,
    room: &str,
    more: &[Value],
) {
    let user = client.user_id().expect("logged in");
    let mut builder = InvitedRoomBuilder::new(id(room));
    let own = json!({
        "type": "m.room.member",
        "state_key": user,
        "sender": sender,
        "content": { "membership": "invite", "reason": "  Come and see " },
    });
    let inviter = json!({
        "type": "m.room.member",
        "state_key": sender,
        "sender": sender,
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

/// A create event that names no room before it.
fn create_alone() -> Value {
    json!({
        "type": "m.room.create",
        "state_key": "",
        "sender": ada(),
        "content": { "creator": ada(), "room_version": "10" },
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
    let read = invitation(&client, &keys, None, room)
        .await
        .expect("invited");
    assert_eq!(read.inviter.name, "Ada");
    assert_eq!(read.inviter.id.as_deref(), Some(ada().as_str()));
    let reason = read.reason.expect("a reason");
    assert_eq!((reason.text.as_str(), reason.cut), ("Come and see", false));
    assert!(!read.space);
    assert!(!read.encrypted, "it does not say so");
    assert_eq!(read.verified, Verified::Unknown);
    assert_eq!((read.rooms.all, read.spaces.all), (0, 0));
    assert_eq!(sent(&server).await, []);

    server.mock_room_join(id(ROOM)).ok().mount().await;
    assert_eq!(
        ask(&client, &keys, ROOM, MembershipAsk::Accept, false).await,
        Ok(MembershipChange::Joined { space: false })
    );
    assert_eq!(sent(&server).await, [request("join", ROOM)]);
    assert!(invitation(&client, &keys, None, room).await.is_none());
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

/// An invitation to a room whose name is encrypted says so, whatever else it
/// has of a name: an older one, or the encrypted event itself, which nobody
/// has the key of yet.
#[tokio::test]
async fn an_invitation_says_that_the_name_is_encrypted() {
    let (server, client) = account().await;
    let keys = Keys::default();
    let state = |kind: &str, key: &str, content: Value| {
        json!({
            "type": kind,
            "state_key": key,
            "sender": ada(),
            "content": content,
        })
    };
    let encryption = |on: bool| {
        let content = json!({
            "algorithm": "m.megolm.v1.aes-sha2",
            "io.element.msc4362.encrypt_state_events": on,
        });
        state("m.room.encryption", "", content)
    };
    let sealed = json!({
        "algorithm": "m.megolm.v1.aes-sha2",
        "ciphertext": "AwgA",
        "session_id": "session",
    });
    let sealed = state("m.room.encrypted", "m.room.name:", sealed);
    let old = state("m.room.name", "", json!({ "name": "Old" }));
    for (room, more, says) in [
        ("!plain:hs.test", vec![encryption(false)], false),
        (
            "!sealed:hs.test",
            vec![encryption(true), sealed.clone()],
            true,
        ),
        ("!older:hs.test", vec![encryption(true), sealed, old], true),
    ] {
        invited(&server, &client, room, &more).await;
        let read = invitation(&client, &keys, None, keys.room(id(room))).await;
        let read = read.expect("invited");
        assert!(read.encrypted, "{room}");
        assert_eq!(read.state_encrypted, says, "{room}");
    }
    assert_eq!(sent(&server).await, []);
}

/// An invitation says what the device knows of its sender, and asks nobody:
/// the rooms and the spaces both are in, those that take only invited
/// people first, five at the most with how many there are; and that the room
/// is encrypted, where the invitation says so.
#[tokio::test]
async fn an_invitation_says_what_the_device_knows_of_its_sender() {
    let (server, client) = account().await;
    let keys = Keys::default();
    // Room, name, whether anybody can join, a space, and Ada's membership.
    let (join, leave) = (MembershipState::Join, MembershipState::Leave);
    for (room, name, public, space, ada_is) in [
        ("!a:a.example", "Atlas", true, false, Some(&join)),
        ("!b:a.example", "beacon", false, false, Some(&join)),
        ("!c:a.example", "Cedar", true, false, Some(&join)),
        ("!d:a.example", "Delta", true, false, Some(&join)),
        ("!e:a.example", "Ember", true, false, Some(&join)),
        ("!f:a.example", "Fjord", false, false, Some(&join)),
        ("!g:a.example", "Garden", false, false, Some(&leave)),
        ("!h:a.example", "Harbour", false, false, None),
        ("!s:a.example", "Station", false, true, Some(&join)),
        ("!t:a.example", "Tower", false, true, None),
    ] {
        joined(&server, &client, room, |f, room| {
            let create = f.create(ada(), RoomVersionId::V10);
            let room = if space {
                room.add_state_event(create.with_space_type())
            } else {
                room.add_state_event(create)
            };
            let rule = if public {
                JoinRule::Public
            } else {
                JoinRule::Invite
            };
            let room = room
                .add_state_event(f.room_name(name))
                .add_state_event(f.room_join_rules(rule));
            match ada_is {
                Some(membership) => {
                    room.add_state_event(f.member(ada()).membership(membership.clone()))
                }
                None => room,
            }
        })
        .await;
    }
    let encryption = json!({
        "type": "m.room.encryption",
        "state_key": "",
        "sender": ada(),
        "content": { "algorithm": "m.megolm.v1.aes-sha2" },
    });
    // With this the SDK would ask for the members.
    let visible = json!({
        "type": "m.room.history_visibility",
        "state_key": "",
        "sender": ada(),
        "content": { "history_visibility": "world_readable" },
    });
    invited(&server, &client, ROOM, &[encryption, visible]).await;

    let asked = async || {
        let requests = server.server().received_requests().await;
        requests.map_or(0, |requests| requests.len())
    };
    let before = asked().await;
    let read = invitation(&client, &keys, None, keys.room(id(ROOM)))
        .await
        .expect("invited");
    let members = members::list(&client, &keys, keys.room(id(ROOM))).await;
    assert_eq!(members.expect("those it names").len(), 2);
    // The page follows the sender as a view that came back does (D283).
    let (events, mut received) = mpsc::unbounded_channel();
    let busy = Busy::default();
    let mut people = People::new(
        client.clone(),
        keys.clone(),
        events,
        busy,
        SendTo::AllDevices,
    );
    let person = PersonIn {
        room: keys.room(id(ROOM)),
        user: keys.user(ada()),
    };
    let cause = Cause::Restored;
    people.command(PersonCommand::Open { person, cause });
    let told = tokio::time::timeout(Duration::from_secs(20), received.recv()).await;
    let Ok(Some(AccountEvent::Person(PersonEvent::Read { details, .. }))) = told else {
        panic!("the sender is followed");
    };
    let shared = details.expect("known").rooms;
    assert_eq!(shared.iter().filter(|room| room.person).count(), 7);
    people.stop().await;
    assert_eq!(asked().await, before, "no server is asked for any of it");

    assert!(read.encrypted);
    let listed = |common: &InCommon| -> Vec<(String, bool)> {
        let listed = common.listed.iter();
        listed
            .map(|room| (room.name.clone(), room.public))
            .collect()
    };
    let room = |name: &str, public| (name.to_owned(), public);
    assert_eq!(
        listed(&read.rooms),
        [
            room("beacon", false),
            room("Fjord", false),
            room("Atlas", true),
            room("Cedar", true),
            room("Delta", true),
        ]
    );
    assert_eq!(read.rooms.all, 6);
    assert_eq!(listed(&read.spaces), [room("Station", false)]);
    assert_eq!(read.spaces.all, 1);
}

/// Whether the account verified the sender is read anew each time: verified,
/// and then changed once their identity is another one. The name of a room
/// they share is cut like any other name.
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_says_that_a_verified_senders_identity_changed() {
    let server = MatrixMockServer::new().await;
    server.mock_crypto_endpoints_preset().await;
    let (client, sender) = server.set_up_alice_and_bob_for_encryption().await;
    let user = sender.user_id().expect("signed in");
    cross_sign(&client).await;
    cross_sign(&sender).await;
    learn_changes(&server, &client, client.user_id().expect("signed in")).await;
    learn_changes(&server, &client, user).await;
    joined(&server, &client, "!long:a.example", |f, room| {
        room.add_state_event(f.member(user).sender(user))
            .add_state_event(f.room_name("n".repeat(200)))
    })
    .await;
    invited_by(&server, &client, user, ROOM, &[]).await;
    let keys = Keys::default();
    let read = async || {
        invitation(&client, &keys, None, keys.room(id(ROOM)))
            .await
            .expect("invited")
    };
    let first = read().await;
    assert_eq!(first.verified, Verified::No);
    let shared = first.rooms.listed.first().expect("the room both are in");
    assert_eq!(shared.name.chars().count(), 101);

    // The window hears of each change, and reads it then.
    let (events, mut heard) = mpsc::unbounded_channel();
    let watch = tokio::spawn(watch_identities(client.clone(), None, events));
    tokio::task::yield_now().await;
    let mut told = async || {
        while let Ok(event) = heard.try_recv() {
            assert!(matches!(event, AccountEvent::Identities));
        }
        cross_sign(&sender).await;
        learn_changes(&server, &client, user).await;
        let event = tokio::time::timeout(Duration::from_secs(20), heard.recv()).await;
        matches!(event, Ok(Some(AccountEvent::Identities)))
    };

    let identity = client.encryption().get_user_identity(user).await;
    let identity = identity.expect("the store is open").expect("known");
    identity.verify().await.expect("the mock takes it");
    learn_changes(&server, &client, user).await;
    assert_eq!(read().await.verified, Verified::Yes);

    assert!(told().await, "a new identity is told");
    assert_eq!(read().await.verified, Verified::Changed);
    watch.abort();
}

/// What a stranger wrote is cut, whatever stands between its lines, and a
/// blank name is none.
#[test]
fn what_a_stranger_wrote_is_cut() {
    let long = "a".repeat(5_000);
    let name = shown_name(&long).expect("a name");
    assert_eq!(name.chars().count(), 101);
    assert!(name.ends_with('…'));
    assert_eq!(
        shown_name(" Ada\r\nLovelace ").as_deref(),
        Some("Ada Lovelace")
    );
    assert_eq!(shown_name(" \n\u{2028} "), None);

    let lines = "line\u{2028}".repeat(20);
    let reason = shown(&lines, Words::Reason);
    assert!(reason.cut);
    assert_eq!(reason.text.lines().count(), 8);
    let listed = shown(&lines, Words::ListedReason);
    assert!(!listed.cut);
    assert_eq!(listed.text.lines().count(), 1);
    let listed = shown(&long, Words::ListedReason);
    assert_eq!((listed.text.chars().count(), listed.cut), (120, true));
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

/// Nothing depends on the homeserver forgetting a declined room: the
/// invitation is declined whatever it answers, the room is no direct chat
/// any more, and the answer does not wait for the many minutes in which the
/// SDK goes on asking.
#[tokio::test]
async fn a_homeserver_that_does_not_forget_holds_nothing_up() {
    let (server, client) = account().await;
    let forget = Mock::given(matchers::method("POST"))
        .and(matchers::path_regex("/forget$"))
        .respond_with(ResponseTemplate::new(500));
    forget.expect(1..).mount(server.server()).await;
    let marked = Mock::given(matchers::method("PUT"))
        .and(matchers::path_regex("/account_data/m.direct$"))
        .and(matchers::body_json(json!({})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})));
    marked.expect(1).mount(server.server()).await;
    let direct = EventFactory::new()
        .direct()
        .add_user(ada().to_owned(), id(ROOM));
    server
        .mock_sync()
        .ok_and_run(&client, |sync| {
            sync.add_global_account_data(direct);
        })
        .await;
    let keys = Keys::default();
    invited(&server, &client, ROOM, &[create_alone()]).await;
    let declined = ask(&client, &keys, ROOM, MembershipAsk::Decline, false);
    assert_eq!(
        tokio::time::timeout(Duration::from_secs(30), declined).await,
        Ok(Ok(MembershipChange::Left))
    );
    server.server().verify().await;
}

/// A room that is declined, and whose inviter asks again, is heard of as any
/// other: the sync goes on (B753).
#[tokio::test]
async fn declining_twice_does_not_break_the_sync() {
    let (server, client) = account().await;
    server.mock_room_forget().ok().mount().await;
    assert!(client.event_cache().is_some(), "the part that broke");
    let keys = Keys::default();
    let user = client.user_id().expect("logged in").to_owned();
    for _again in 0..3 {
        invited(&server, &client, ROOM, &[create_alone()]).await;
        assert_eq!(
            ask(&client, &keys, ROOM, MembershipAsk::Decline, false).await,
            Ok(MembershipChange::Left)
        );
        let left = EventFactory::new()
            .room(id(ROOM))
            .sender(&user)
            .member(&user)
            .membership(MembershipState::Leave);
        let room = LeftRoomBuilder::new(id(ROOM)).add_timeline_event(left);
        server.sync_room(&client, room).await;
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
/// account is in as its predecessor, or the room itself, and where the client
/// holds no create event that could say.
#[tokio::test]
async fn leaving_follows_no_predecessor() {
    for predecessor in [Some(PRIVATE), Some(ROOM), None] {
        let (server, client) = account().await;
        let keys = Keys::default();
        joined(&server, &client, PRIVATE, |f, room| {
            room.add_state_event(f.create(ada(), RoomVersionId::V10))
        })
        .await;
        joined(&server, &client, ROOM, |f, room| match predecessor {
            Some(before) => {
                room.add_state_event(f.create(ada(), RoomVersionId::V10).predecessor(id(before)))
            }
            None => room,
        })
        .await;
        assert_eq!(
            ask(&client, &keys, ROOM, MembershipAsk::Leave, true).await,
            Ok(MembershipChange::Left)
        );
        assert_eq!(sent(&server).await, [request("leave", ROOM)]);
    }
}

/// A reason goes out with a leave and with a declined invitation, in the
/// one request for that room, also where the SDK's own leave, which takes no
/// reason, could have been used. White space is no reason.
#[tokio::test]
async fn a_leave_says_why() {
    for (why, body) in [
        (" moved away\n", json!({ "reason": "moved away" })),
        ("  ", json!({})),
    ] {
        for ask in [MembershipAsk::Leave, MembershipAsk::Decline] {
            let (server, client) = account().await;
            let keys = Keys::default();
            if ask == MembershipAsk::Leave {
                joined(&server, &client, ROOM, |f, room| {
                    room.add_state_event(f.create(ada(), RoomVersionId::V10))
                })
                .await;
            } else {
                invited(&server, &client, ROOM, &[]).await;
            }
            assert_eq!(
                ask_why(&client, &keys, ROOM, ask, true, Some(why)).await,
                Ok(MembershipChange::Left)
            );
            assert_eq!(sent(&server).await, [request("leave", ROOM)]);
            let requests = server.server().received_requests().await;
            let leave = requests
                .unwrap_or_default()
                .into_iter()
                .find(|r| r.url.path().ends_with("/leave"))
                .expect("the leave");
            let sent: Value = serde_json::from_slice(&leave.body).unwrap_or(json!({}));
            assert_eq!(sent, body, "{ask:?}");
        }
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
        // Without waiting for a sync, which need not tell of it (B752).
        let room = client.get_room(id(ROOM)).expect("known");
        assert_eq!(room.state(), RoomState::Left);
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
            reason: Reason::given("spam"),
            stop: Some(stop),
            done,
        };
        run(&client, &keys, command, |_| {}).await;
        answer.await.expect("an answer")
    };
    assert_eq!(leave(stop.step(3)).await, Ok(MembershipChange::Left));
    for way in [Way::Out, Way::PutOff, Way::Out] {
        assert_eq!(ways.recv().await, Some((3, way)));
    }
    // Without waiting for a sync, which need not tell of it (B752).
    let room = client.get_room(id(ROOM)).expect("known");
    assert_eq!(room.state(), RoomState::Left);
    let before = sent(&server).await;
    assert_eq!(before, [request("leave", ROOM), request("leave", ROOM)]);
    let bodies = server.server().received_requests().await.expect("kept");
    let mut bodies = bodies.iter().filter(|r| r.url.path().ends_with("/leave"));
    assert!(bodies.all(|r| {
        r.body_json::<Value>()
            .is_ok_and(|b| b == json!({ "reason": "spam" }))
    }));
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
    let why = Reason::given("hello");
    assert_eq!(
        join_listed(&client, &keys, &gate, href, why.as_ref(), &stop).await,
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
    // The reason goes with each try.
    let body =
        |r: &matrix_sdk::test_utils::wiremock::Request| r.body_json::<Value>().expect("JSON");
    assert!(
        joins
            .iter()
            .all(|r| body(r) == json!({ "reason": "hello" }))
    );
    let nowhere = "https://matrix.to/#/@ada:a.example";
    assert_eq!(
        join_listed(&client, &keys, &gate, nowhere, None, &stop).await,
        Err(Failure::UnknownRoom)
    );

    // An invitation is taken up whole or not at all, and there is no join to
    // say why for where the account is in the room.
    server
        .sync_room(&client, InvitedRoomBuilder::new(id(ROOM)))
        .await;
    let again = join_listed(&client, &keys, &gate, href, why.as_ref(), &stop).await;
    assert_eq!(again, Err(Failure::ReasonForInvitation));
    // Also where the link names it by an address, which only the homeserver
    // can tell (B690).
    let alias = server.mock_room_directory_resolve_alias();
    alias.ok(ROOM, Vec::new()).mount().await;
    let named = "https://matrix.to/#/#garden:a.example";
    let again = join_listed(&client, &keys, &gate, named, why.as_ref(), &stop).await;
    assert_eq!(again, Err(Failure::ReasonForInvitation));
    server
        .sync_room(&client, JoinedRoomBuilder::new(id(ROOM)))
        .await;
    let again = join_listed(&client, &keys, &gate, href, why.as_ref(), &stop).await;
    assert_eq!(again, Err(Failure::ReasonForJoined));
    let again = join_listed(&client, &keys, &gate, href, None, &stop).await;
    assert_eq!(again, Ok(()));
    assert_eq!(ways.try_recv().ok(), None);
}

/// An address nobody answers for is no join that may have been made, and an
/// invitation whose join got no answer is one.
#[tokio::test]
async fn a_join_is_unclear_only_once_it_was_sent() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let keys = Keys::default();
    let gate = ReadOnly::new(client.clone(), keys.clone(), AcctId::new_random(), None);
    server
        .sync_room(&client, InvitedRoomBuilder::new(id(ROOM)))
        .await;
    Mock::given(matchers::path_regex("/directory/room/|/join"))
        .respond_with(ResponseTemplate::new(502))
        .mount(server.server())
        .await;
    for (href, failure) in [
        ("https://matrix.to/#/%23nowhere:a.example", Failure::Refused),
        ("https://matrix.to/#/!room:a.example", Failure::Unclear),
    ] {
        let (_steers, stop) = stopper();
        let joined = join_listed(&client, &keys, &gate, href, None, &stop).await;
        assert_eq!(joined, Err(failure), "{href}");
    }
}
