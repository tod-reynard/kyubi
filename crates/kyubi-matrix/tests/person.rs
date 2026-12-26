// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what the actor knows and asks of a person
//! (`kyubi_matrix::account::person`, D440 to D443) against matrix-sdk's
//! `MatrixMockServer`: a panel that came back with a saved window asks the
//! homeserver nothing; opening one asks once for the profile and, of a
//! homeserver that offers it, for the mutual rooms, page by page; a room the
//! server names counts only if the account is in it; a refresh that fails
//! keeps what was there; the devices are asked for by their own button only,
//! and only of a person whose list the account does not follow; a member
//! event is followed; and a closed person sends nothing more. An account
//! another one's panel looks through asks nothing until its turn comes, then
//! only what the core lets out, and the names it is given never reach its
//! crypto store. Every identifier is synthetic.

use std::time::Duration;

use kyubi_core::membership::JoinRule as Rule;
use kyubi_core::person::{Cause, DeviceReads, Unsent};
use kyubi_matrix::account::SendTo;
use kyubi_matrix::account::actor::{AccountEvent, Busy};
use kyubi_matrix::account::members::{Membership, Power, Role};
use kyubi_matrix::account::person::{
    Asked, People, PersonCommand, PersonDetails, PersonEvent, PersonIn, PersonRef, RoleThere, Seen,
    SeenRoom, Turn, Verified,
};
use kyubi_matrix::account::rows::Keys;
use matrix_sdk::Client;
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::ruma::events::room::join_rules::JoinRule;
use matrix_sdk::ruma::events::room::member::MembershipState;
use matrix_sdk::ruma::{RoomId, RoomVersionId, UserId, mxc_uri, room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{
    method, path, path_regex, query_param, query_param_is_missing,
};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::json;
use tokio::sync::mpsc;

fn ken() -> &'static UserId {
    user_id!("@ken:hs.test")
}

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// The people one account's panels follow, and what they send.
struct Rig {
    people: People,
    received: mpsc::UnboundedReceiver<AccountEvent>,
    person: PersonIn,
    busy: Busy,
}

impl Rig {
    fn new(client: &Client, keys: &Keys, user: &UserId) -> Self {
        Self::sending(client, keys, user, SendTo::AllDevices)
    }

    /// As [`Rig::new`], for an account whose room keys go to `send_to`.
    fn sending(client: &Client, keys: &Keys, user: &UserId, send_to: SendTo) -> Self {
        let (events, received) = mpsc::unbounded_channel();
        let busy = Busy::default();
        Self {
            people: People::new(client.clone(), keys.clone(), events, busy.clone(), send_to),
            received,
            person: PersonIn {
                room: keys.room(tea()),
                user: keys.user(user),
            },
            busy,
        }
    }

    fn open(&mut self, cause: Cause) {
        let person = self.person;
        self.people.command(PersonCommand::Open { person, cause });
    }

    fn look(&mut self, who: &UserId) {
        let who = person_ref(who);
        self.people.command(PersonCommand::Look { who });
    }

    fn look_ask(&mut self, who: &UserId, cause: Cause, turn: Turn) {
        let who = person_ref(who);
        self.people
            .command(PersonCommand::LookAsk { who, cause, turn });
    }

    /// The next reading for another account's panel that `wanted` holds of.
    async fn seen(&mut self, wanted: impl Fn(&Seen) -> bool) -> Seen {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match self.received.recv().await.expect("the person is followed") {
                    AccountEvent::Person(PersonEvent::Looked { seen, .. }) if wanted(&seen) => {
                        return *seen;
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("a reading in time")
    }

    fn ask(&mut self, cause: Cause) {
        let person = self.person;
        self.people.command(PersonCommand::Ask { person, cause });
    }

    /// The next reading that `wanted` holds of.
    async fn next(&mut self, wanted: impl Fn(&PersonDetails) -> bool) -> PersonDetails {
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match self.received.recv().await.expect("the person is followed") {
                    AccountEvent::Person(PersonEvent::Read {
                        person,
                        details: Some(details),
                    }) if wanted(&details) => {
                        assert_eq!(person, self.person);
                        return *details;
                    }
                    _ => {}
                }
            }
        })
        .await
        .expect("a reading in time")
    }
}

fn person_ref(user: &UserId) -> PersonRef {
    PersonRef::of(user.as_str()).expect("a user ID")
}

/// The rooms of `rooms` the person is in.
fn shared(rooms: &[SeenRoom]) -> Vec<&SeenRoom> {
    rooms.iter().filter(|room| room.person).collect()
}

/// A client in `!tea` and `!garden` with Ken in the first, and in `!quiet`
/// without him.
async fn joined(server: &MatrixMockServer, client: &Client) {
    for (room, with_ken) in [
        (tea(), true),
        (room_id!("!garden:hs.test"), false),
        (room_id!("!quiet:hs.test"), false),
    ] {
        let f = EventFactory::new().room(room).sender(ken());
        let mut builder = JoinedRoomBuilder::new(room);
        if with_ken {
            builder = builder.add_state_event(f.member(ken()).display_name("Ken Sato"));
        }
        server.sync_room(client, builder).await;
    }
}

/// The paths asked so far that end with one of the panel's requests.
async fn asked(server: &MatrixMockServer) -> Vec<String> {
    let requests = server.server().received_requests().await;
    requests
        .unwrap_or_default()
        .iter()
        .map(|request| request.url.path().to_owned())
        .filter(|path| {
            path.contains("/profile/") || path.contains("mutual_rooms") || path.contains("/keys/")
        })
        .collect()
}

async fn mock_profile(server: &MatrixMockServer, answer: ResponseTemplate, times: u64) {
    Mock::given(method("GET"))
        .and(path_regex("^/_matrix/client/v3/profile/[^/]+$"))
        .respond_with(answer)
        .up_to_n_times(times)
        .mount(server.server())
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restored_panel_asks_nothing_and_reads_the_store() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, ken());
    let before = asked(&server).await;
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    assert_eq!(read.name.as_deref(), Some("Ken Sato"));
    assert_eq!(read.user_id, "@ken:hs.test");
    assert_eq!(read.membership, Some(Membership::Joined));
    assert_eq!(read.verified, Verified::Unknown);
    assert_eq!(
        (read.profile_asked, read.mutual_asked),
        (Asked::No, Asked::No)
    );
    assert_eq!(read.rooms.len(), 3, "every room the account is in");
    let shared = shared(&read.rooms);
    assert_eq!(shared.len(), 1, "the room the store has him in");
    let nick = shared[0].nick.as_ref().map(|nick| nick.text.as_str());
    assert_eq!(nick, Some("Ken Sato"));
    assert!(!shared[0].space);
    assert!(!read.own && read.devices.is_empty());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(asked(&server).await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_asks_for_the_profile_and_the_mutual_rooms_once() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_feature("uk.half-shot.msc2666.query_mutual_rooms.stable", true)
        .ok()
        .mount()
        .await;
    let client = server.client_builder().no_server_versions().build().await;
    client.supported_versions().await.expect("versions");
    joined(&server, &client).await;
    mock_profile(
        &server,
        ResponseTemplate::new(200).set_body_json(json!({
            "displayname": "Ken",
            "gay.fomx.biography": { "m.text": [{ "body": "Tea." }] }
        })),
        1,
    )
    .await;
    // The refresh finds the server broken.
    mock_profile(&server, ResponseTemplate::new(400), 100).await;
    let rooms = || path("/_matrix/client/v1/mutual_rooms");
    Mock::given(method("GET"))
        .and(rooms())
        .and(query_param("user_id", "@ken:hs.test"))
        .and(query_param_is_missing("from"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "count": 3, "joined": ["!garden:hs.test"], "next_batch": "more"
        })))
        .mount(server.server())
        .await;
    Mock::given(method("GET"))
        .and(rooms())
        .and(query_param("from", "more"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "count": 3, "joined": ["!tea:hs.test", "!elsewhere:hs.test"]
        })))
        .mount(server.server())
        .await;
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, ken());
    rig.open(Cause::Opened);
    let done = |read: &PersonDetails| {
        read.profile_asked != Asked::Running && read.mutual_asked != Asked::Running
    };
    let read = rig.next(done).await;
    assert_eq!(
        (read.profile_asked, read.mutual_asked),
        (Asked::Answered, Asked::Answered)
    );
    let profile = read.profile.as_ref().expect("a profile");
    assert_eq!(
        profile.bio.as_ref().map(|bio| bio.text.as_str()),
        Some("Tea.")
    );
    assert_eq!(
        read.name.as_deref(),
        Some("Ken"),
        "the profile's name first"
    );
    let mut rooms: Vec<_> = shared(&read.rooms)
        .iter()
        .filter_map(|room| keys.room_id(room.room))
        .collect();
    rooms.sort();
    assert_eq!(rooms, [room_id!("!garden:hs.test"), tea()]);
    let mut first = asked(&server).await;
    // The mock server's client uploads its keys after each sync.
    first.retain(|path| !path.contains("/keys/"));
    assert_eq!(first.len(), 3, "one profile, two pages: {first:?}");

    rig.ask(Cause::Refreshed);
    let read = rig
        .next(|read| read.profile_asked == Asked::Failed && done(read))
        .await;
    assert!(read.profile.is_some(), "what was there stays");
    assert_eq!(shared(&read.rooms).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_that_is_not_there_is_said_so() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    mock_profile(
        &server,
        ResponseTemplate::new(404)
            .set_body_json(json!({ "errcode": "M_NOT_FOUND", "error": "none" })),
        1,
    )
    .await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.open(Cause::Opened);
    let read = rig.next(|read| read.profile_asked == Asked::Missing).await;
    assert_eq!(read.mutual_asked, Asked::No, "the server does not offer it");
    assert!(read.profile.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_own_user_has_no_mutual_rooms_and_its_devices_are_followed() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    let own = client.user_id().expect("signed in").to_owned();
    let mut rig = Rig::new(&client, &Keys::default(), &own);
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    assert!(read.own && read.rooms.is_empty());
    assert!(read.devices_followed && !read.devices_askable);
    let here: Vec<_> = read.devices.iter().filter(|device| device.this).collect();
    assert!(here.iter().all(|device| device.reads == DeviceReads::Reads));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_devices_are_asked_for_by_their_own_button_only() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    Mock::given(method("POST"))
        .and(path_regex("/keys/query$"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "device_keys": {} })))
        .mount(server.server())
        .await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    assert!(!read.devices_followed && read.devices_askable);
    let before = asked(&server).await.len();
    rig.ask(Cause::KeysAsked);
    let read = rig.next(|read| read.devices_asked == Asked::Answered).await;
    assert!(read.devices.is_empty());
    let after = asked(&server).await;
    assert_eq!(after.len(), before + 1);
    assert!(
        after
            .last()
            .is_some_and(|path| path.ends_with("/keys/query"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_is_followed_until_the_person_is_closed() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.open(Cause::Restored);
    rig.next(|_| true).await;
    let f = EventFactory::new().room(tea()).sender(ken());
    let renamed = |name: &str| {
        JoinedRoomBuilder::new(tea()).add_timeline_event(f.member(ken()).display_name(name))
    };
    server.sync_room(&client, renamed("Ken S.")).await;
    let read = rig
        .next(|read| read.name.as_deref() == Some("Ken S."))
        .await;
    assert!(
        !format!("{read:?}").contains("Ken"),
        "nothing printed names him"
    );
    let person = rig.person;
    rig.people.command(PersonCommand::Close { person });
    server.sync_room(&client, renamed("Kenji")).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let _nothing = rig.received.try_recv().unwrap_err();
}

/// Stopping ends the requests too: once it returns, nothing the follower
/// started still holds the client, however long the homeserver takes.
#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_account_has_no_request_left() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    let late = ResponseTemplate::new(200)
        .set_body_json(json!({}))
        .set_delay(Duration::from_secs(60));
    mock_profile(&server, late, 1).await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.open(Cause::Opened);
    rig.next(|read| read.profile_asked == Asked::Running).await;
    assert!(rig.busy.get() > 0, "the request is on its way");
    rig.people.stop().await;
    assert_eq!(rig.busy.get(), 0);
}

/// Alice's client, which has a cross-signing identity and knows Bob's
/// device, and both in `!tea`. With `signed`, Bob's device is signed by a cross-signing identity of Bob's.
async fn alice_and_bob(server: &MatrixMockServer, signed: bool) -> (Client, Client) {
    server.mock_crypto_endpoints_preset().await;
    let (alice, bob) = server.set_up_alice_and_bob_for_encryption().await;
    let [alice_id, bob_id] = [&alice, &bob].map(|c| c.user_id().expect("signed in").to_owned());
    cross_sign(&alice).await;
    if signed {
        cross_sign(&bob).await;
    }
    for user in [&alice_id, &bob_id] {
        learn_changes(server, &alice, user).await;
    }
    let f = EventFactory::new().room(tea()).sender(&bob_id);
    let room = JoinedRoomBuilder::new(tea())
        .add_state_event(f.member(&alice_id).sender(&alice_id))
        .add_state_event(f.member(&bob_id));
    server.sync_room(&alice, room).await;
    (alice, bob)
}

/// Gives `client`'s user a new cross-signing identity, which signs its
/// device.
pub(crate) async fn cross_sign(client: &Client) {
    let encryption = client.encryption();
    encryption
        .bootstrap_cross_signing(None)
        .await
        .expect("the mock takes the keys");
}

/// Lets `client` hear that `user`'s devices changed, and ask for them.
pub(crate) async fn learn_changes(server: &MatrixMockServer, client: &Client, user: &UserId) {
    for _ in 0..2 {
        server
            .mock_sync()
            .ok_and_run(client, |sync| {
                sync.add_change_device(user);
            })
            .await;
    }
}

/// What the panel says of Bob's one device where Alice's room keys go to
/// `send_to`, and of Bob.
async fn bobs_device(alice: &Client, bob: &Client, send_to: SendTo) -> (DeviceReads, Verified) {
    let bob = bob.user_id().expect("signed in");
    let mut rig = Rig::sending(alice, &Keys::default(), bob, send_to);
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    assert!(read.devices_followed && !read.devices_askable);
    assert_eq!(read.devices.len(), 1);
    let device = &read.devices[0];
    assert!(!device.this, "it is not the one that shows it");
    (device.reads, read.verified)
}

/// A device its owner did not sign gets the keys of an account that sends
/// them to all devices, and not those of one that wants a signature.
#[tokio::test(flavor = "multi_thread")]
async fn an_unsigned_device_reads_only_where_all_devices_do() {
    let server = MatrixMockServer::new().await;
    let (alice, bob) = alice_and_bob(&server, false).await;
    for (send_to, reads) in [
        (SendTo::AllDevices, DeviceReads::Reads),
        (SendTo::CrossSignedDevices, DeviceReads::NotSigned),
    ] {
        let (says, verified) = bobs_device(&alice, &bob, send_to).await;
        assert_eq!((says, verified), (reads, Verified::Unknown), "{send_to:?}");
    }
}

/// A device its owner signed gets the keys under both. Once Alice blocked
/// it, it gets none where they go to all devices; the SDK's cross-signing
/// rule does not look at that (verification.md, PV-9).
#[tokio::test(flavor = "multi_thread")]
async fn a_signed_device_reads_until_it_is_blocked() {
    let server = MatrixMockServer::new().await;
    let (alice, bob) = alice_and_bob(&server, true).await;
    for send_to in [SendTo::AllDevices, SendTo::CrossSignedDevices] {
        let says = bobs_device(&alice, &bob, send_to).await;
        assert_eq!(says, (DeviceReads::Reads, Verified::No), "{send_to:?}");
    }
    let says = bobs_device(&alice, &bob, SendTo::VerifiedDevices).await;
    assert_eq!(says, (DeviceReads::NotVerified, Verified::No));

    let user = bob.user_id().expect("signed in");
    let device = bob.device_id().expect("signed in");
    let device = alice.encryption().get_device(user, device).await;
    let device = device.expect("the store is open").expect("Alice knows it");
    let blocked = device.set_local_trust(LocalTrust::BlackListed).await;
    blocked.expect("the store is open");
    for (send_to, reads) in [
        (SendTo::AllDevices, DeviceReads::Blocked),
        (SendTo::VerifiedDevices, DeviceReads::Blocked),
        (SendTo::CrossSignedDevices, DeviceReads::Reads),
    ] {
        let (says, _) = bobs_device(&alice, &bob, send_to).await;
        assert_eq!(says, reads, "{send_to:?}");
    }
}

/// Once Alice verified Bob his signed device is verified through him. When
/// his identity is another one after that, the panel says so, and under
/// `cross-signed-devices` nothing is sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_verified_person_whose_identity_changed_is_said_to_have() {
    let server = MatrixMockServer::new().await;
    let (alice, bob) = alice_and_bob(&server, true).await;
    let user = bob.user_id().expect("signed in");
    let identity = alice.encryption().get_user_identity(user).await;
    let identity = identity
        .expect("the store is open")
        .expect("Alice knows it");
    identity
        .verify()
        .await
        .expect("the mock takes the signature");
    learn_changes(&server, &alice, user).await;
    let says = bobs_device(&alice, &bob, SendTo::VerifiedDevices).await;
    assert_eq!(says, (DeviceReads::Reads, Verified::Yes));

    cross_sign(&bob).await;
    learn_changes(&server, &alice, user).await;
    for (send_to, reads) in [
        (SendTo::AllDevices, DeviceReads::Reads),
        (
            SendTo::CrossSignedDevices,
            DeviceReads::NothingSent(Unsent::OwnerChanged),
        ),
    ] {
        let says = bobs_device(&alice, &bob, send_to).await;
        assert_eq!(says, (reads, Verified::Changed), "{send_to:?}");
    }
}

/// A room's role is the person's there, with the exact power level; a space
/// says it is one; and an invited room shares nothing.
#[tokio::test(flavor = "multi_thread")]
async fn every_shared_room_has_its_own_role() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let space = room_id!("!allotments:hs.test");
    for (room, level) in [(tea(), 50), (space, 30)] {
        let f = EventFactory::new().room(room).sender(ken());
        let mut levels = f.power_levels().set_users([(ken(), level)]).into_content();
        levels.users_default = if room == space { 30 } else { 0 }.into();
        let mut builder = JoinedRoomBuilder::new(room)
            .add_state_event(f.member(ken()).display_name("Ken Sato"))
            .add_state_event(f.event(levels).state_key(""));
        let create = f.create(ken(), RoomVersionId::V10);
        builder = builder.add_state_event(if room == space {
            create.with_space_type()
        } else {
            create
        });
        server.sync_room(&client, builder).await;
    }
    let keys = Keys::default();
    let mut rig = Rig::new(&client, &keys, ken());
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    let there = |role, level, everyone| {
        Some(RoleThere {
            role,
            power: Power::Level(level),
            everyone,
        })
    };
    let role = |room: &RoomId| {
        let seen = read.rooms.iter().find(|seen| seen.room == keys.room(room));
        let seen = seen.expect("the account is in it");
        (seen.space, seen.role)
    };
    assert_eq!(
        role(tea()),
        (false, there(Role::Moderator, 50, 0)),
        "a moderator"
    );
    assert_eq!(
        role(space),
        (true, there(Role::User, 30, 30)),
        "as everyone in that one"
    );
}

/// Who can join a shared room comes with it, and a change of that is told.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_room_says_who_can_join_it() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let f = EventFactory::new().room(tea()).sender(ken());
    let joined = JoinedRoomBuilder::new(tea()).add_state_event(f.member(ken()));
    server.sync_room(&client, joined).await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    assert!(read.rooms[0].rule == Rule::Other, "nothing said so");
    for (says, rule) in [
        (JoinRule::Invite, Rule::Invite),
        (JoinRule::Public, Rule::Public),
    ] {
        let changed = JoinedRoomBuilder::new(tea()).add_state_event(f.room_join_rules(says));
        server.sync_room(&client, changed).await;
        rig.next(|read| read.rooms[0].rule == rule).await;
    }
}

/// A view that stays open reads the shared rooms again when one of them gets
/// another name or picture, and when the account leaves one.
#[tokio::test(flavor = "multi_thread")]
async fn a_shared_room_that_changes_is_read_again() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let f = EventFactory::new().room(tea()).sender(ken());
    let joined = JoinedRoomBuilder::new(tea()).add_state_event(f.member(ken()));
    server.sync_room(&client, joined).await;
    // One that shows the person, and one another account's view looks through.
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.open(Cause::Restored);
    let read = rig.next(|_| true).await;
    assert!(read.rooms[0].face.avatar.is_none());
    let mut through = Rig::new(&client, &Keys::default(), ken());
    through.look(ken());
    through.seen(|seen| seen.rooms.len() == 1).await;

    let named = JoinedRoomBuilder::new(tea()).add_state_event(f.room_name("Night trains"));
    server.sync_room(&client, named).await;
    let called = |rooms: &[SeenRoom]| rooms[0].name == "Night trains";
    rig.next(|read| called(&read.rooms)).await;
    through.seen(|seen| called(&seen.rooms)).await;

    let picture = f.room_avatar().url(mxc_uri!("mxc://hs.test/tea"));
    let pictured = JoinedRoomBuilder::new(tea()).add_state_event(picture);
    server.sync_room(&client, pictured).await;
    rig.next(|read| read.rooms[0].face.avatar.is_some()).await;

    let own = client.user_id().expect("a session");
    let left = f.member(own).membership(MembershipState::Leave);
    let left = LeftRoomBuilder::new(tea()).add_timeline_event(left);
    server.sync_room(&client, left).await;
    rig.next(|read| read.rooms.is_empty()).await;
    through.seen(|seen| seen.rooms.is_empty()).await;
}

/// How another account's panel looks through this one.
const THROUGH: Turn = Turn {
    online: true,
    rooms: true,
    names: true,
};

/// Looking through an account reads its store and asks nothing, whatever it
/// has; when its turn comes it asks once for what the core lets out. The
/// names it is given stay out of its crypto store, and nothing printed names
/// anybody.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_looked_through_asks_only_at_its_turn() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_feature("uk.half-shot.msc2666.query_mutual_rooms.stable", true)
        .ok()
        .mount()
        .await;
    let client = server.client_builder().no_server_versions().build().await;
    client.supported_versions().await.expect("versions");
    joined(&server, &client).await;
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v1/mutual_rooms"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "count": 1, "joined": ["!garden:hs.test"]
        })))
        .mount(server.server())
        .await;
    Mock::given(method("POST"))
        .and(path_regex("/keys/query$"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "device_keys": {
            "@ken:hs.test": { "TABLET": {
                "algorithms": [], "device_id": "TABLET", "user_id": "@ken:hs.test",
                "keys": {}, "signatures": {},
                "unsigned": { "device_display_name": "Kitchen tablet" }
            } }
        } })),
        )
        .mount(server.server())
        .await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    let before = asked(&server).await;
    rig.look(ken());
    let seen = rig.seen(|_| true).await;
    assert_eq!(shared(&seen.rooms).len(), 1);
    assert_eq!((seen.rooms_asked, seen.names_asked), (Asked::No, Asked::No));
    assert!(!seen.own && !seen.follows && seen.names.is_empty());

    // Neither an account that is offline nor a view that came back asks.
    let offline = Turn {
        online: false,
        ..THROUGH
    };
    rig.look_ask(ken(), Cause::Opened, offline);
    rig.look_ask(ken(), Cause::Restored, THROUGH);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(asked(&server).await, before);

    rig.look_ask(ken(), Cause::Opened, THROUGH);
    let seen = rig
        .seen(|seen| (seen.rooms_asked, seen.names_asked) == (Asked::Answered, Asked::Answered))
        .await;
    assert_eq!(shared(&seen.rooms).len(), 2);
    let name = seen.names.get("TABLET").map(|name| name.text.as_str());
    assert_eq!(name, Some("Kitchen tablet"));
    let after = asked(&server).await;
    assert_eq!(after.len(), before.len() + 2, "{after:?}");
    let devices = client.encryption().get_user_devices(ken()).await;
    let devices = devices.expect("the store is open");
    assert_eq!(devices.devices().count(), 0, "the names are only words");
    let printed = format!("{seen:?}");
    for word in ["Kitchen", "TABLET", "hs.test", "Ken"] {
        assert!(!printed.contains(word), "{word} in {printed}");
    }
}

/// Once the other account's panel is closed, its turn asks nothing, and a
/// change is not sent on.
#[tokio::test(flavor = "multi_thread")]
async fn a_look_that_ended_asks_and_says_nothing() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_feature("uk.half-shot.msc2666.query_mutual_rooms.stable", true)
        .ok()
        .mount()
        .await;
    let client = server.client_builder().no_server_versions().build().await;
    client.supported_versions().await.expect("versions");
    joined(&server, &client).await;
    let mut rig = Rig::new(&client, &Keys::default(), ken());
    rig.look(ken());
    rig.seen(|_| true).await;
    let who = person_ref(ken());
    rig.people.command(PersonCommand::EndLook { who });
    rig.look_ask(ken(), Cause::Opened, THROUGH);
    let f = EventFactory::new().room(tea()).sender(ken());
    let renamed =
        JoinedRoomBuilder::new(tea()).add_timeline_event(f.member(ken()).display_name("Ken S."));
    server.sync_room(&client, renamed).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // The client's own requests after a sync are about keys only.
    let asked = asked(&server).await;
    assert!(!asked.iter().any(|path| path.contains("mutual_rooms")));
    let _nothing = rig.received.try_recv().unwrap_err();
}

/// Somebody the account shares no room with, as a link may name them (D714):
/// the view has their user ID at once and their profile once the homeserver
/// answers, and lists every room as one they are not in.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_in_no_room_of_the_account_is_read() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    joined(&server, &client).await;
    let answer = ResponseTemplate::new(200).set_body_json(json!({ "displayname": "Mika" }));
    mock_profile(&server, answer, 1).await;
    let mut rig = Rig::new(&client, &Keys::default(), user_id!("@mika:other.test"));
    rig.open(Cause::Opened);
    let read = rig.next(|read| read.profile_asked == Asked::Answered).await;
    assert_eq!(read.user_id, "@mika:other.test");
    assert_eq!(read.name.as_deref(), Some("Mika"));
    assert_eq!(read.membership, None);
    assert!(!read.own);
    assert_eq!(read.rooms.len(), 3);
    assert_eq!(shared(&read.rooms).len(), 0);
}
