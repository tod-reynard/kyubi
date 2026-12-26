// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's member list (`kyubi_matrix::account::members`)
//! against matrix-sdk's `MatrixMockServer`: a room's joined, invited, left
//! and banned members arrive by interned key with their display names,
//! power levels and roles, the account's own marked, from one `/members`
//! request; a creator of a version 12 room has the creator's power; a room
//! the account does not know is refused without a request; an open list
//! is sent again from the store when the account's sync brings a member
//! event; and a member's direct room is found among the client's direct
//! rooms, none is refused, and a key the actor never made is refused; once
//! the user agreed, a member without one gets a new direct room.
//! Every identifier is synthetic.

use std::time::Duration;

use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::members::{
    self, ChatError, Member, Members, MembersCommand, MembersError, MembersEvent, Membership,
    Power, Role, chat_reply,
};
use kyubi_matrix::account::reach::Reaches;
use kyubi_matrix::account::rows::{Keys, RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{RoomVersionId, UserId, event_id, int, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use tokio::sync::mpsc;

/// An account that is the user's only one.
fn reaches(keys: &Keys) -> Reaches {
    Reaches::new(AcctId::new_random(), None, keys.clone())
}

/// A member as the tests compare them: the user ID the key names, then
/// what the view gets.
type Seen = (String, Option<String>, bool, Membership, Power, Role);

fn seen(keys: &Keys, listed: &[Member]) -> Vec<Seen> {
    let mut seen: Vec<Seen> = listed
        .iter()
        .map(|m| {
            let user = keys.user_id(m.user).expect("interned by the actor");
            (
                user.to_string(),
                m.display_name.clone(),
                m.own,
                m.membership,
                m.power,
                m.role,
            )
        })
        .collect();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    seen
}

#[tokio::test(flavor = "multi_thread")]
async fn the_members_arrive_by_key_with_membership_power_and_role() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_owned();
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    server
        .mock_get_members()
        .ok(vec![
            factory
                .member(user_id!("@alice:hs.test"))
                .display_name("Alice")
                .event_id(event_id!("$m1:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@bob:hs.test"))
                .event_id(event_id!("$m2:hs.test"))
                .into_raw(),
            factory
                .member(own.clone())
                .display_name("Me")
                .event_id(event_id!("$m3:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@carol:hs.test"))
                .leave()
                .event_id(event_id!("$m4:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@dave:hs.test"))
                .membership(MembershipState::Ban)
                .event_id(event_id!("$m5:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@erin:hs.test"))
                .membership(MembershipState::Invite)
                .display_name("Erin")
                .event_id(event_id!("$m6:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@frank:hs.test"))
                .membership(MembershipState::Knock)
                .event_id(event_id!("$m7:hs.test"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;
    let _room = server
        .sync_room(
            &client,
            // matrix-sdk-base 0.20 reads power levels only once it knows the
            // room's creators, from its create event (`Room::power_levels`); a
            // version 11 room gives its creator no power of its own.
            JoinedRoomBuilder::new(room_id)
                .add_state_event(
                    factory
                        .create(user_id!("@alice:hs.test"), RoomVersionId::V11)
                        .event_id(event_id!("$create:hs.test")),
                )
                .add_state_event(
                    factory
                        .power_levels()
                        .sender(user_id!("@alice:hs.test"))
                        .set_users([
                            (user_id!("@alice:hs.test").to_owned(), int!(100)),
                            (own.clone(), int!(50)),
                        ])
                        .event_id(event_id!("$pl:hs.test")),
                ),
        )
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let listed = members::list(&client, &keys, room)
        .await
        .expect("the members are read");
    // Those a composer may mention: who is in the room or invited, without
    // the account, which may notify the whole room. With every member in the
    // store the homeserver is not asked again.
    for full in [false, true] {
        let mentionable = members::mentionable(&client, &keys, room, full)
            .await
            .expect("the store reads");
        let mut people: Vec<(String, Option<String>)> = mentionable
            .people
            .iter()
            .map(|p| (p.user_id.clone(), p.display_name.clone()))
            .collect();
        people.sort();
        let named = |id: &str, name: Option<&str>| (id.to_owned(), name.map(ToOwned::to_owned));
        assert_eq!(
            people,
            [
                named("@alice:hs.test", Some("Alice")),
                named("@bob:hs.test", None),
                named("@erin:hs.test", Some("Erin")),
            ]
        );
        assert!(mentionable.everyone && mentionable.whole);
        let banned = mentionable.banned.iter().map(|p| p.user_id.as_str());
        assert_eq!(banned.collect::<Vec<_>>(), ["@dave:hs.test"]);
    }
    assert!(
        members::mentionable(&client, &keys, RoomKey(9_999), false)
            .await
            .is_none()
    );
    let mut wanted: Vec<Seen> = vec![
        (
            "@alice:hs.test".to_owned(),
            Some("Alice".to_owned()),
            false,
            Membership::Joined,
            Power::Level(100),
            Role::Administrator,
        ),
        (
            "@bob:hs.test".to_owned(),
            None,
            false,
            Membership::Joined,
            Power::Level(0),
            Role::User,
        ),
        (
            "@carol:hs.test".to_owned(),
            None,
            false,
            Membership::Left,
            Power::Level(0),
            Role::User,
        ),
        (
            "@dave:hs.test".to_owned(),
            None,
            false,
            Membership::Banned,
            Power::Level(0),
            Role::User,
        ),
        (
            "@erin:hs.test".to_owned(),
            Some("Erin".to_owned()),
            false,
            Membership::Invited,
            Power::Level(0),
            Role::User,
        ),
        (
            own.to_string(),
            Some("Me".to_owned()),
            true,
            Membership::Joined,
            Power::Level(50),
            Role::Moderator,
        ),
        (
            "@frank:hs.test".to_owned(),
            None,
            false,
            Membership::Asking,
            Power::Level(0),
            Role::User,
        ),
    ];
    wanted.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        seen(&keys, &listed),
        wanted,
        "every membership with its power and role"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_creator_of_a_version_12_room_has_the_creators_power() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_owned();
    let room_id = room_id!("!v12:hs.test");
    let factory = EventFactory::new().room(room_id);
    server
        .mock_get_members()
        .ok(vec![
            factory
                .member(own.clone())
                .event_id(event_id!("$m1:hs.test"))
                .into_raw(),
            factory
                .member(user_id!("@alice:hs.test"))
                .event_id(event_id!("$m2:hs.test"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;
    let _room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id)
                .add_state_event(
                    factory
                        .create(own.clone(), RoomVersionId::V12)
                        .event_id(event_id!("$create:hs.test")),
                )
                .add_state_event(
                    factory
                        .power_levels()
                        .sender(own.clone())
                        .event_id(event_id!("$pl:hs.test")),
                ),
        )
        .await;
    let keys = Keys::default();
    let listed = members::list(&client, &keys, keys.room(room_id))
        .await
        .expect("the members are read");
    let powers: Vec<(String, Power, Role)> = seen(&keys, &listed)
        .into_iter()
        .map(|(user, _, _, _, power, role)| (user, power, role))
        .collect();
    let mut wanted = vec![
        (own.to_string(), Power::Creator, Role::Creator),
        ("@alice:hs.test".to_owned(), Power::Level(0), Role::User),
    ];
    wanted.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(powers, wanted, "the creator is above every number");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_room_is_refused_without_a_request() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    server
        .mock_get_members()
        .ok(Vec::new())
        .never()
        .mount()
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id!("!elsewhere:hs.test"));
    let refused = members::list(&client, &keys, room).await;
    assert!(matches!(refused, Err(MembersError::UnknownRoom)));
}

/// The next member list the actor sends for `room` within a few seconds.
async fn next_list(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
    room: RoomKey,
) -> Vec<Member> {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv())
            .await
            .expect("a member list within ten seconds")
            .expect("the events channel stays open");
        if let AccountEvent::Members(MembersEvent::List {
            room: r, outcome, ..
        }) = event
            && r == room
        {
            return outcome.expect("the list is read");
        }
    }
}

/// An open list is sent once from `/members`, and again from the store,
/// with no second request, when the account's sync brings a member who
/// joins; a closed list is not sent again.
#[tokio::test(flavor = "multi_thread")]
async fn an_open_list_follows_a_member_who_joins() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_owned();
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    server
        .mock_get_members()
        .ok(vec![
            factory
                .member(own.clone())
                .display_name("Me")
                .event_id(event_id!("$m1:hs.test"))
                .into_raw(),
        ])
        .mock_once()
        .mount()
        .await;
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (events, mut received) = mpsc::unbounded_channel();
    let mut members = Members::new(
        client.clone(),
        keys.clone(),
        reaches(&keys),
        events,
        Busy::default(),
    );
    members.command(MembersCommand::Open { room });
    let first = next_list(&mut received, room).await;
    assert_eq!(first.len(), 1, "the account alone");

    let _room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(
                factory
                    .member(user_id!("@grace:hs.test"))
                    .display_name("Grace")
                    .event_id(event_id!("$m2:hs.test")),
            ),
        )
        .await;
    let second = next_list(&mut received, room).await;
    let names: Vec<Option<String>> = {
        let mut names: Vec<Option<String>> =
            second.iter().map(|m| m.display_name.clone()).collect();
        names.sort();
        names
    };
    assert_eq!(
        names,
        [Some("Grace".to_owned()), Some("Me".to_owned())],
        "the member who joined, read from the store"
    );

    members.command(MembersCommand::Close { room });
    let _room = server
        .sync_room(
            &client,
            JoinedRoomBuilder::new(room_id).add_timeline_event(
                factory
                    .member(user_id!("@heidi:hs.test"))
                    .event_id(event_id!("$m3:hs.test")),
            ),
        )
        .await;
    // Longer than a followed list waits after a change (`SETTLE`).
    let quiet = tokio::time::timeout(Duration::from_millis(1500), received.recv()).await;
    assert!(
        !matches!(quiet, Ok(Some(AccountEvent::Members(_)))),
        "a closed list is not sent again"
    );
}

/// A refresh asks the server although the store has every member: a sync
/// that left a change out does not say so, and the store goes on without it
/// (B410).
#[tokio::test(flavor = "multi_thread")]
async fn a_refreshed_list_has_what_the_sync_left_out() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_owned();
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    let me = factory
        .member(own)
        .event_id(event_id!("$m1:hs.test"))
        .into_raw();
    let grace = |membership, id| {
        factory
            .member(user_id!("@grace:hs.test"))
            .membership(membership)
            .event_id(id)
            .into_raw()
    };
    let before = server
        .mock_get_members()
        .ok(vec![
            me.clone(),
            grace(MembershipState::Join, event_id!("$m2:hs.test")),
        ])
        .expect(1)
        .mount_as_scoped()
        .await;
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let (events, mut received) = mpsc::unbounded_channel();
    let mut members = Members::new(
        client.clone(),
        keys.clone(),
        reaches(&keys),
        events,
        Busy::default(),
    );
    let joined = |list: &[Member]| {
        list.iter()
            .filter(|m| m.membership == Membership::Joined)
            .count()
    };
    members.command(MembersCommand::Open { room });
    assert_eq!(joined(&next_list(&mut received, room).await), 2);
    drop(before);

    server
        .mock_get_members()
        .ok(vec![
            me,
            grace(MembershipState::Leave, event_id!("$m3:hs.test")),
        ])
        .mock_once()
        .mount()
        .await;
    members.command(MembersCommand::Refresh { room });
    assert_eq!(joined(&next_list(&mut received, room).await), 1);
}

/// Whom a pattern is held against is read from the server although the store
/// has every member, and whoever left is not among them.
#[tokio::test(flavor = "multi_thread")]
async fn everybody_is_read_anew() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let own = client.user_id().expect("logged in").to_owned();
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    let me = factory
        .member(&own)
        .event_id(event_id!("$m1:hs.test"))
        .into_raw();
    let person = |user: &UserId, membership, id| {
        factory
            .member(user)
            .membership(membership)
            .event_id(id)
            .into_raw()
    };
    let grace = user_id!("@grace:hs.test");
    let before = server
        .mock_get_members()
        .ok(vec![
            me.clone(),
            person(grace, MembershipState::Join, event_id!("$m2:hs.test")),
        ])
        .expect(1)
        .mount_as_scoped()
        .await;
    let _room = server
        .sync_room(&client, JoinedRoomBuilder::new(room_id))
        .await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let known = members::everybody(&client, &keys, room).await;
    assert_eq!(known.expect("the server answers").len(), 2);
    drop(before);

    server
        .mock_get_members()
        .ok(vec![
            me,
            person(grace, MembershipState::Leave, event_id!("$m3:hs.test")),
            person(
                user_id!("@heidi:hs.test"),
                MembershipState::Join,
                event_id!("$m4:hs.test"),
            ),
            person(
                user_id!("@ivan:hs.test"),
                MembershipState::Ban,
                event_id!("$m5:hs.test"),
            ),
        ])
        .mock_once()
        .mount()
        .await;
    let known = members::everybody(&client, &keys, room).await;
    let mut known: Vec<(String, bool)> = known
        .expect("the server answers")
        .into_iter()
        .map(|m| (m.user_id, m.own))
        .collect();
    known.sort();
    let mut wanted = [
        (own.to_string(), true),
        ("@heidi:hs.test".to_owned(), false),
        ("@ivan:hs.test".to_owned(), false),
    ];
    wanted.sort();
    assert_eq!(known, wanted);
    assert!(
        members::everybody(&client, &keys, RoomKey(9_999))
            .await
            .is_none()
    );
}

/// `OpenChat` answers the joined direct room the account shares with a
/// member, by the core's `link_opens`; a member it shares none with is
/// refused with `NoChat`, and a key the actor never made with
/// `NoSuchMember`. Nothing is created.
#[tokio::test(flavor = "multi_thread")]
async fn a_members_direct_room_is_found_and_none_is_refused() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let dm_id = room_id!("!dm:hs.test");
    let alice = user_id!("@alice:hs.test");
    let bob = user_id!("@bob:hs.test");
    let f = EventFactory::new();
    server
        .mock_sync()
        .ok_and_run(&client, |builder| {
            builder
                .add_global_account_data(f.direct().add_user(alice, dm_id))
                .add_joined_room(JoinedRoomBuilder::new(room_id))
                .add_joined_room(JoinedRoomBuilder::new(dm_id));
        })
        .await;
    server.mock_create_room().ok().never().mount().await;
    let keys = Keys::default();
    let (events, _received) = mpsc::unbounded_channel();
    let mut members = Members::new(
        client.clone(),
        keys.clone(),
        reaches(&keys),
        events,
        Busy::default(),
    );
    let mut ask = |member: UserKey| {
        let (done, answer) = chat_reply();
        members.command(MembersCommand::OpenChat { member, done });
        answer
    };

    let found = ask(keys.user(alice)).await.expect("answered");
    assert_eq!(found.ok(), Some(keys.room(dm_id)), "the direct room");

    let none = ask(keys.user(bob)).await.expect("answered");
    assert!(
        matches!(none, Err(ChatError::NoChat(None))),
        "no direct room with this member"
    );

    let unknown = ask(UserKey(u64::MAX)).await.expect("answered");
    assert!(matches!(unknown, Err(ChatError::NoSuchMember)));
}

/// `StartChat`, which the view sends once the user agreed (`room::StartDm`),
/// asks the core again, confirmed: a member with a joined direct room has
/// it opened and nothing created, a member with none gets one through
/// `createRoom` (inventory row 47), and a key the actor never made is
/// refused without a request.
#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_chat_opens_the_direct_room_or_creates_one() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let dm_id = room_id!("!dm:hs.test");
    let alice = user_id!("@alice:hs.test");
    let bob = user_id!("@bob:hs.test");
    let f = EventFactory::new();
    server
        .mock_sync()
        .ok_and_run(&client, |builder| {
            builder
                .add_global_account_data(f.direct().add_user(alice, dm_id))
                .add_joined_room(JoinedRoomBuilder::new(room_id))
                .add_joined_room(JoinedRoomBuilder::new(dm_id));
        })
        .await;
    // `MockEndpoint::ok` answers with this room ID.
    let created = room_id!("!room:example.org");
    server.mock_create_room().ok().expect(1).mount().await;
    let keys = Keys::default();
    let (events, _received) = mpsc::unbounded_channel();
    let mut members = Members::new(
        client.clone(),
        keys.clone(),
        reaches(&keys),
        events,
        Busy::default(),
    );
    let mut start = |member: UserKey| {
        let (done, answer) = chat_reply();
        members.command(MembersCommand::StartChat {
            member,
            own: None,
            done,
        });
        answer
    };

    let found = start(keys.user(alice)).await.expect("answered");
    assert_eq!(
        found.ok(),
        Some(keys.room(dm_id)),
        "the existing direct room"
    );

    let started = start(keys.user(bob)).await.expect("answered");
    assert_eq!(started.ok(), Some(keys.room(created)), "a new direct room");

    let unknown = start(UserKey(u64::MAX)).await.expect("answered");
    assert!(matches!(unknown, Err(ChatError::NoSuchMember)));

    let bodies: Vec<serde_json::Value> = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/_matrix/client/v3/createRoom")
        .map(|r| serde_json::from_slice(&r.body).expect("json body"))
        .collect();
    assert_eq!(
        bodies.len(),
        1,
        "one room created, for the member without one"
    );
    assert_eq!(bodies[0]["is_direct"], true);
    assert_eq!(bodies[0]["invite"], serde_json::json!(["@bob:hs.test"]));
}
