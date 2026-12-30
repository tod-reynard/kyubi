// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the actor's member list (`kyubi_matrix::account::members`)
//! against matrix-sdk's `MatrixMockServer`: a room's joined, invited, left
//! and banned members arrive by interned key with their display names,
//! power levels and roles, the account's own marked, from one `/members`
//! request; a creator of a version 12 room has the creator's power; a room
//! the account does not know is refused without a request; an open list
//! is sent again from the store when the account's sync brings a member
//! event; the members the store knows are sent before the homeserver has
//! answered; a very large room's members are asked for once, by the actor; and a member's direct room is found among the client's direct
//! rooms, none is refused, and a key the actor never made is refused; once
//! the user agreed, a member without one gets a new direct room.
//! Every identifier is synthetic.

use std::time::Duration;

use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::members::{
    self, ChatError, Member, Members, MembersCommand, MembersError, MembersEvent, MembersOutcome,
    Membership, Power, Rest, Role, chat_reply,
};
use kyubi_matrix::account::reach::Reaches;
use kyubi_matrix::account::rows::{Keys, RoomKey, UserKey};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{RoomVersionId, UserId, event_id, int, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex, query_param};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use serde_json::json;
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

/// What the actor next sends about the members of `room`, within a few
/// seconds.
async fn next_read(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
    room: RoomKey,
) -> (MembersOutcome, Rest) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.recv())
            .await
            .expect("a member list within ten seconds")
            .expect("the events channel stays open");
        if let AccountEvent::Members(MembersEvent::List {
            room: r,
            outcome,
            rest,
            ..
        }) = event
            && r == room
        {
            return (outcome, rest);
        }
    }
}

/// The next member list of `room` that does not wait for more.
async fn next_list(
    events: &mut mpsc::UnboundedReceiver<AccountEvent>,
    room: RoomKey,
) -> Vec<Member> {
    loop {
        let (outcome, rest) = next_read(events, room).await;
        if rest != Rest::Coming {
            return outcome.expect("the list is read");
        }
    }
}

/// The user IDs of `list` and their names and memberships, in order.
fn who(list: &[Member]) -> Vec<(&str, Option<&str>, Membership)> {
    let mut who: Vec<_> = list
        .iter()
        .map(|m| (m.user_id.as_str(), m.display_name.as_deref(), m.membership))
        .collect();
    who.sort_by_key(|(user, ..)| *user);
    who
}

/// The members the store knows are sent before the homeserver has answered,
/// and stay when it refuses: only the error follows. A change that comes
/// later is sent as a list that still lacks members.
#[tokio::test(flavor = "multi_thread")]
async fn the_members_known_come_first_and_stay_when_the_rest_does_not_come() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    Mock::given(method("GET"))
        .and(path_regex("/members$"))
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(json!({ "errcode": "M_FORBIDDEN", "error": "synthetic" }))
                .set_delay(Duration::from_millis(300)),
        )
        .expect(1)
        .mount(server.server())
        .await;
    let grace = user_id!("@grace:hs.test");
    let heidi = user_id!("@heidi:hs.test");
    let joins = |user: &UserId, id| factory.member(user).event_id(id);
    let first =
        JoinedRoomBuilder::new(room_id).add_timeline_event(joins(grace, event_id!("$m1:hs.test")));
    let _room = server.sync_room(&client, first).await;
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

    let (known, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::Coming);
    assert_eq!(known.expect("from the store").len(), 1);
    let (refused, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::Unread);
    assert!(matches!(refused, Err(MembersError::Request(_))));

    let second =
        JoinedRoomBuilder::new(room_id).add_timeline_event(joins(heidi, event_id!("$m2:hs.test")));
    let _room = server.sync_room(&client, second).await;
    let (changed, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::Unread, "nobody asked again");
    assert_eq!(changed.expect("from the store").len(), 2);
}

/// While a refresh takes its time, a change the sync brings is shown. When
/// the refresh fails, the list from before stays, with the change. A server's
/// passing failure is met with one more try.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_shown_while_a_very_large_room_is_asked_for() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    let (grace, heidi) = (user_id!("@grace:hs.test"), user_id!("@heidi:hs.test"));
    let joined = json!({
        "type": "m.room.member",
        "event_id": "$m1:hs.test",
        "room_id": room_id,
        "sender": grace,
        "state_key": grace,
        "origin_server_ts": 1,
        "content": { "membership": "join" },
    });
    let answers = Mock::given(method("GET"))
        .and(path_regex("/members$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "chunk": [joined] })))
        .expect(1)
        .mount_as_scoped(server.server())
        .await;
    let large = JoinedRoomBuilder::new(room_id)
        .set_room_summary(json!({ "m.joined_member_count": 20_000 }));
    let _room = server.sync_room(&client, large).await;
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
    assert_eq!(next_list(&mut received, room).await.len(), 1);
    drop(answers);

    let _fails = Mock::given(method("GET"))
        .and(path_regex("/members$"))
        .respond_with(ResponseTemplate::new(502).set_delay(Duration::from_secs(2)))
        .expect(2)
        .mount_as_scoped(server.server())
        .await;
    members.command(MembersCommand::Refresh { room });
    let joins = JoinedRoomBuilder::new(room_id)
        .add_timeline_event(factory.member(heidi).event_id(event_id!("$m2:hs.test")));
    let _room = server.sync_room(&client, joins).await;
    let (changed, _) = next_read(&mut received, room).await;
    assert_eq!(changed.expect("before the answer").len(), 2);
    let (failed, _) = next_read(&mut received, room).await;
    assert!(failed.is_err(), "both tries failed");

    let leaves = JoinedRoomBuilder::new(room_id).add_timeline_event(
        factory
            .member(heidi)
            .membership(MembershipState::Leave)
            .event_id(event_id!("$m3:hs.test")),
    );
    let _room = server.sync_room(&client, leaves).await;
    let (changed, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::SomeWhoLeft);
    let changed = changed.expect("from what is held");
    let memberships: Vec<Membership> = who(&changed).into_iter().map(|w| w.2).collect();
    assert_eq!(memberships, [Membership::Joined, Membership::Left]);
}

/// Whom a pattern is held against in a very large room has whoever joined
/// while the homeserver answered, and nobody who left meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn everybody_of_a_very_large_room_has_who_joined_meanwhile() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    let (grace, heidi) = (user_id!("@grace:hs.test"), user_id!("@heidi:hs.test"));
    let ivan = user_id!("@ivan:hs.test");
    let joined = |user: &UserId, id: &str| {
        json!({
            "type": "m.room.member",
            "event_id": id,
            "room_id": room_id,
            "sender": user,
            "state_key": user,
            "origin_server_ts": 1,
            "content": { "membership": "join" },
        })
    };
    let chunk = [joined(grace, "$m1:hs.test"), joined(heidi, "$m2:hs.test")];
    Mock::given(method("GET"))
        .and(path_regex("/members$"))
        .and(query_param("not_membership", "leave"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "chunk": chunk }))
                .set_delay(Duration::from_secs(2)),
        )
        .expect(1)
        .mount(server.server())
        .await;
    let large = JoinedRoomBuilder::new(room_id)
        .set_room_summary(json!({ "m.joined_member_count": 20_000 }));
    let _room = server.sync_room(&client, large).await;
    let keys = Keys::default();
    let room = keys.room(room_id);
    let meanwhile = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let changes = JoinedRoomBuilder::new(room_id)
            .add_timeline_event(factory.member(ivan).event_id(event_id!("$m3:hs.test")))
            .add_timeline_event(
                factory
                    .member(heidi)
                    .membership(MembershipState::Leave)
                    .event_id(event_id!("$m4:hs.test")),
            );
        server.sync_room(&client, changes).await
    };
    let (known, _room) = tokio::join!(members::everybody(&client, &keys, room), meanwhile);
    let known = known.expect("the server answers");
    let users: Vec<&str> = who(&known).into_iter().map(|w| w.0).collect();
    assert_eq!(users, [grace.as_str(), ivan.as_str()]);
}

/// The members of a very large room are asked for by the actor, without
/// those who left, and held beside the store: a member event and new power
/// levels change the list without another request. Those the store knows to
/// have left are in the list. A name that somebody else put into a member's
/// ban is not theirs.
#[tokio::test(flavor = "multi_thread")]
async fn a_very_large_room_is_asked_for_once_and_followed() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let room_id = room_id!("!room:hs.test");
    let factory = EventFactory::new().room(room_id);
    let (grace, heidi) = (user_id!("@grace:hs.test"), user_id!("@heidi:hs.test"));
    let (ivan, judy) = (user_id!("@ivan:hs.test"), user_id!("@judy:hs.test"));
    let member = |sender: &UserId, user: &UserId, id: &str, membership: &str, name: &str| {
        json!({
            "type": "m.room.member",
            "event_id": id,
            "room_id": room_id,
            "sender": sender,
            "state_key": user,
            "origin_server_ts": 1,
            "content": { "membership": membership, "displayname": name },
        })
    };
    Mock::given(method("GET"))
        .and(path_regex("/members$"))
        .and(query_param("not_membership", "leave"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "chunk": [
            member(grace, grace, "$m1:hs.test", "join", "Grace"),
            member(heidi, heidi, "$m2:hs.test", "join", "Heidi"),
            member(grace, ivan, "$m3:hs.test", "ban", "A name Grace gave"),
        ] })))
        .expect(1)
        .mount(server.server())
        .await;
    let large = JoinedRoomBuilder::new(room_id)
        .set_room_summary(json!({ "m.joined_member_count": 20_000 }))
        // Power levels are read only once the room's creator is known.
        .add_state_event(
            factory
                .create(grace, RoomVersionId::V11)
                .event_id(event_id!("$create:hs.test")),
        )
        .add_timeline_event(
            factory
                .member(judy)
                .membership(MembershipState::Leave)
                .event_id(event_id!("$m4:hs.test")),
        );
    let _room = server.sync_room(&client, large).await;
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

    let (known, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::Coming);
    assert_eq!(known.expect("from the store").len(), 1);
    let (whole, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::SomeWhoLeft);
    assert_eq!(
        who(&whole.expect("the server answers")),
        [
            (grace.as_str(), Some("Grace"), Membership::Joined),
            (heidi.as_str(), Some("Heidi"), Membership::Joined),
            (ivan.as_str(), None, Membership::Banned),
            (judy.as_str(), None, Membership::Left),
        ]
    );

    let change = JoinedRoomBuilder::new(room_id)
        .add_timeline_event(
            factory
                .member(heidi)
                .membership(MembershipState::Leave)
                .event_id(event_id!("$m5:hs.test")),
        )
        .add_timeline_event(
            factory
                .power_levels()
                .sender(grace)
                .set_users([(grace.to_owned(), int!(100))])
                .event_id(event_id!("$p1:hs.test")),
        );
    let _room = server.sync_room(&client, change).await;
    let (changed, rest) = next_read(&mut received, room).await;
    assert_eq!(rest, Rest::SomeWhoLeft);
    let changed = changed.expect("from what is held");
    let of = |user: &UserId| changed.iter().find(|m| m.user_id == user.as_str());
    assert_eq!(changed.len(), 4);
    assert_eq!(of(heidi).map(|m| m.membership), Some(Membership::Left));
    assert_eq!(
        of(grace).map(|m| (m.power, m.role, m.listed)),
        Some((Power::Level(100), Role::Administrator, true))
    );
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
