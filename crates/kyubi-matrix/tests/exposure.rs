// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of what an account gives away
//! (`kyubi_matrix::account::exposure` and `linked`, D590, D591) against
//! matrix-sdk's `MatrixMockServer`: reading the store asks the homeserver
//! nothing; a check asks for devices, profile and bound addresses once
//! each, and a part that fails leaves the others; clearing the time zone
//! takes off the names the profile has; and what two accounts have in
//! common comes out without saying which account of another profile it was.
//! Every identifier is synthetic.

use kyubi_core::privacy_audit::DeviceName;
use kyubi_matrix::account::exposure::{Checked, ExposureCommand, OwnDevice, renewed, run};
use kyubi_matrix::account::linked::{Linked, Of, Place, number};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::room_id;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::oneshot;

fn local() -> [String; 2] {
    ["den-host".to_owned(), "osuser".to_owned()]
}

/// The requests the account's own acts made, as `METHOD path`, sorted.
async fn asked(server: &MatrixMockServer) -> Vec<String> {
    let requests = server.server().received_requests().await;
    let mut asked: Vec<String> = requests
        .unwrap_or_default()
        .iter()
        .map(|request| format!("{} {}", request.method, request.url.path()))
        .filter(|line| {
            ["/profile/", "/devices", "/3pid"]
                .iter()
                .any(|part| line.contains(part))
        })
        .collect();
    asked.sort();
    asked
}

async fn answers(server: &MatrixMockServer, at: &str, status: u16, body: Value) {
    Mock::given(method("GET"))
        .and(path_regex(at))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(server.server())
        .await;
}

async fn read(client: &Client, acct: AcctId, linked: &Linked) -> Vec<OwnDevice> {
    let (done, answer) = oneshot::channel();
    let command = ExposureCommand::Read { done };
    run(client.clone(), acct, Some(linked.clone()), local(), command).await;
    answer.await.expect("answered")
}

async fn check(client: &Client) -> Checked {
    let (done, answer) = oneshot::channel();
    let command = ExposureCommand::Check { done };
    run(client.clone(), AcctId::new_random(), None, local(), command).await;
    answer.await.expect("answered")
}

async fn clear(client: &Client) -> bool {
    let (done, answer) = oneshot::channel();
    let command = ExposureCommand::ClearTimeZone { done };
    run(client.clone(), AcctId::new_random(), None, local(), command).await;
    answer.await.expect("answered")
}

/// The dashboard opens on what the store has: this device, whether it is
/// signed, and nothing asked.
#[tokio::test(flavor = "multi_thread")]
async fn reading_the_store_asks_nothing() {
    let server = MatrixMockServer::new().await;
    server.mock_crypto_endpoints_preset().await;
    let (alice, _bob) = server.set_up_alice_and_bob_for_encryption().await;
    let acct = AcctId::new_random();
    let before = read(&alice, acct, &Linked::default()).await;
    assert!(
        before.iter().all(|device| device.signed.is_none()),
        "no identity is known yet"
    );
    alice
        .encryption()
        .bootstrap_cross_signing(None)
        .await
        .expect("the mock takes the keys");
    for _ in 0..2 {
        let user = alice.user_id().expect("signed in").to_owned();
        server
            .mock_sync()
            .ok_and_run(&alice, |sync| {
                sync.add_change_device(&user);
            })
            .await;
    }
    let after = read(&alice, acct, &Linked::default()).await;
    assert_eq!(after.len(), 1);
    assert!(after[0].this);
    assert_eq!(after[0].signed, Some(true));
    assert_eq!((after[0].seen, &after[0].address), (None, &None));
    assert_eq!(asked(&server).await, Vec::<String>::new());
}

/// A check asks each question once, says which device is which, and marks
/// a name that holds one of the user's own strings.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_asks_each_thing_once() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let this = client.device_id().expect("signed in").to_string();
    answers(
        &server,
        "/devices$",
        200,
        json!({ "devices": [
            { "device_id": "OLD", "display_name": "osuser's laptop",
              "last_seen_ip": "192.0.2.7", "last_seen_ts": 5 },
            { "device_id": this, "last_seen_ts": 3 },
            { "device_id": "WEB", "display_name": "Firefox on Linux", "last_seen_ts": 9 },
        ]}),
    )
    .await;
    answers(
        &server,
        "/profile/[^/]+$",
        200,
        json!({ "us.cloke.msc4175.tz": "Etc/UTC" }),
    )
    .await;
    answers(
        &server,
        "/account/3pid$",
        200,
        json!({ "threepids": [
            { "medium": "email", "address": "a@example.test", "validated_at": 1, "added_at": 1 },
            { "medium": "msisdn", "address": "15550100", "validated_at": 1, "added_at": 1 },
        ]}),
    )
    .await;
    let checked = check(&client).await;
    let devices = checked.devices.expect("devices");
    let seen: Vec<_> = devices.iter().map(|d| (d.this, d.kind, d.seen)).collect();
    assert_eq!(
        seen,
        [
            (true, DeviceName::Unnamed, Some(3)),
            (false, DeviceName::Software, Some(9)),
            (false, DeviceName::Reveals, Some(5)),
        ]
    );
    assert_eq!(devices[2].address.as_deref(), Some("192.0.2.7"));
    assert_eq!(checked.time_zone, Some(true));
    let bound = checked.bound.expect("bound");
    assert_eq!(
        bound.iter().map(|b| b.phone).collect::<Vec<_>>(),
        [false, true]
    );
    assert!(checked.at > 0);
    let asked = asked(&server).await;
    assert_eq!(asked.len(), 3, "{asked:?}");
}

/// A homeserver that refuses one question still answers the others, and
/// nothing is made up for the one it refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_part_leaves_the_others() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let no = json!({ "errcode": "M_FORBIDDEN", "error": "no" });
    answers(&server, "/devices$", 200, json!({ "devices": [] })).await;
    answers(
        &server,
        "/profile/[^/]+$",
        200,
        json!({ "displayname": "Kit" }),
    )
    .await;
    answers(&server, "/account/3pid$", 403, no).await;
    let checked = check(&client).await;
    assert_eq!(checked.devices, Some(Vec::new()));
    assert_eq!(checked.time_zone, Some(false));
    assert_eq!(checked.bound, None);
}

/// Clearing deletes the field under the name the profile has, says so when
/// the homeserver refuses, and sends no deletion for a field that is not
/// there.
#[tokio::test(flavor = "multi_thread")]
async fn clearing_the_time_zone_deletes_what_is_there() {
    for (profile, status, cleared, deletions) in [
        (json!({ "m.tz": "Etc/UTC" }), 200, true, 1),
        (json!({ "m.tz": "Etc/UTC" }), 403, false, 1),
        (json!({ "displayname": "Kit" }), 200, true, 0),
    ] {
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_versions(vec!["v1.16"])
            .ok()
            .mount()
            .await;
        let client = server.client_builder().no_server_versions().build().await;
        answers(&server, "/profile/[^/]+$", 200, profile).await;
        let body = if status == 200 {
            json!({})
        } else {
            json!({ "errcode": "M_FORBIDDEN", "error": "no" })
        };
        Mock::given(method("DELETE"))
            .and(path_regex("/profile/[^/]+/m.tz$"))
            .respond_with(ResponseTemplate::new(status).set_body_json(body))
            .mount(server.server())
            .await;
        assert_eq!(clear(&client).await, cleared);
        let sent = asked(&server).await;
        let deleted = sent
            .iter()
            .filter(|line| line.starts_with("DELETE"))
            .count();
        assert_eq!(deleted, deletions, "{sent:?}");
    }
}

fn place(acct: AcctId, server: &str, address: Option<&str>) -> Place {
    Place {
        acct,
        server: number(Of::Server, server),
        address: address.map(|address| number(Of::Address, address)),
    }
}

/// Two accounts of the profile share a room and one of them shares another
/// with an account elsewhere, of which the answer says only that there is
/// one. A room of one account is left out, and so are the rooms of an
/// account that was removed.
#[tokio::test]
async fn what_accounts_share_is_told_without_the_other_profile() {
    let linked = Linked::default();
    let [first, second, foreign, silent] = [(); 4].map(|()| AcctId::new_random());
    linked.record_rooms(first, ["!tea:a", "!garden:a", "!own:a"].into_iter());
    linked.record_rooms(second, ["!tea:a"].into_iter());
    linked.record_rooms(foreign, ["!garden:a", "!hidden:a"].into_iter());
    linked.record_name(first, Some("Kit"));
    linked.record_name(second, Some(" kit "));
    linked.record_name(foreign, Some(""));
    let own = [place(first, "a", Some("direct")), place(second, "b", None)];
    let others = [
        place(foreign, "a", Some("direct")),
        place(silent, "c", None),
    ];

    let links = linked.links(&own, &others);
    assert_eq!(links.accounts[0].name, links.accounts[1].name);
    assert!(links.accounts[0].name.is_some());
    assert_eq!(links.accounts[1].address, None, "Tor has no one address");
    assert_eq!(links.elsewhere.servers.len(), 2);
    assert_eq!(
        links.elsewhere.addresses,
        [links.accounts[0].address.expect("direct")]
    );
    assert!(links.elsewhere.names.is_empty(), "an empty name is no name");
    let mut rooms: Vec<_> = links
        .rooms
        .iter()
        .map(|room| (room.accounts.clone(), room.elsewhere))
        .collect();
    rooms.sort();
    assert_eq!(rooms, [(vec![0], true), (vec![0, 1], false)]);
    assert_eq!((links.unread, links.unnamed), (1, 0));

    linked.forget(foreign);
    let links = linked.links(&own, &others);
    assert_eq!(links.rooms.len(), 1);
    assert_eq!(links.unread, 2);
}

/// A text of one kind is never the number of the same text of another, and
/// no `Debug` output shows what was found.
#[tokio::test(flavor = "multi_thread")]
async fn numbers_and_debug_give_nothing_away() {
    assert_ne!(number(Of::Name, "x"), number(Of::Room, "x"));
    assert_eq!(number(Of::Name, "x"), number(Of::Name, "x"));
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let device = json!({ "device_id": "SECRETID", "display_name": "secret name",
        "last_seen_ip": "192.0.2.7" });
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/devices"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "devices": [device] })))
        .mount(server.server())
        .await;
    let checked = check(&client).await;
    let shown = format!("{checked:?} {:?}", checked.devices);
    for text in ["secret", "SECRETID", "192.0.2"] {
        assert!(!shown.contains(text), "{shown}");
    }
}

/// The account records the rooms it is in when its store is read.
#[tokio::test(flavor = "multi_thread")]
async fn reading_the_store_records_the_rooms() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let tea = room_id!("!tea:hs.test");
    server.sync_room(&client, JoinedRoomBuilder::new(tea)).await;
    let linked = Linked::default();
    let [here, there] = [(); 2].map(|()| AcctId::new_random());
    linked.record_rooms(there, [tea.as_str()].into_iter());
    read(&client, here, &linked).await;
    let links = linked.links(&[place(here, "a", None), place(there, "a", None)], &[]);
    assert_eq!(links.rooms.len(), 1);
    assert_eq!(links.rooms[0].accounts, [0, 1]);
}

/// The list a homeserver gave is brought up to date with what the store
/// heard since, and only with that: a device the store never had stays, and
/// so does a name the store had from the start.
#[test]
fn the_list_follows_the_store() {
    let device = |key: u64, named: u64, signed: bool| OwnDevice {
        key,
        named,
        name: Some(format!("name {named}")),
        kind: DeviceName::Other,
        seen: None,
        address: None,
        this: false,
        signed: Some(signed),
    };
    let listed = [
        device(1, 1, true),
        device(2, 2, true),
        device(3, 3, true),
        device(4, 4, false),
    ];
    // 4 has no keys, and the store never named 1 as the homeserver does.
    let then = [device(1, 10, true), device(2, 2, true), device(3, 3, true)];
    let same = renewed(&listed, &then, &then);
    assert_eq!(same, listed);
    // 2 has a new name and lost its signature, 3 was signed out, and 5 in.
    let now = [
        device(1, 10, true),
        device(2, 20, false),
        device(5, 5, false),
    ];
    let after: Vec<_> = renewed(&listed, &then, &now)
        .into_iter()
        .map(|d| (d.key, d.named, d.signed))
        .collect();
    assert_eq!(
        after,
        [
            (1, 1, Some(true)),
            (2, 20, Some(false)),
            (4, 4, Some(false)),
            (5, 5, Some(false)),
        ]
    );
}

/// Whoever compares accounts hears of each change, and of no repeat.
#[test]
fn a_change_is_heard_once() {
    let linked = Linked::default();
    let mut changes = linked.changes();
    let acct = AcctId::new_random();
    let mut heard = |what: &dyn Fn()| {
        what();
        let heard = changes.has_changed().expect("open");
        changes.mark_unchanged();
        heard
    };
    assert!(heard(&|| linked.record_name(acct, Some("Kit"))));
    assert!(!heard(&|| linked.record_name(acct, Some("kit "))));
    assert!(heard(&|| linked.record_name(acct, None)));
    assert!(heard(&|| linked.record_rooms(acct, ["!a:a"].into_iter())));
    assert!(!heard(&|| linked.record_rooms(acct, ["!a:a"].into_iter())));
    assert!(heard(&|| linked.forget(acct)));
}

/// A check records the name the profile has now, and a word of the user's
/// too short to mean anything marks no device.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_records_the_name() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let device = json!({ "device_id": "WEB", "display_name": "Pixel" });
    answers(&server, "/devices$", 200, json!({ "devices": [device] })).await;
    let profile = json!({ "displayname": "Kit" });
    answers(&server, "/profile/[^/]+$", 200, profile).await;
    let linked = Linked::default();
    let [here, there] = [(); 2].map(|()| AcctId::new_random());
    linked.record_name(there, Some("Kit"));
    let places = [place(here, "a", None), place(there, "b", None)];
    assert_eq!(linked.links(&places, &[]).unnamed, 1);
    let (done, answer) = oneshot::channel();
    let command = ExposureCommand::Check { done };
    let local = ["pi".to_owned(), "osuser".to_owned()];
    run(client, here, Some(linked.clone()), local, command).await;
    let devices = answer.await.expect("answered").devices.expect("devices");
    assert_ne!(devices[0].kind, DeviceName::Reveals);
    let links = linked.links(&places, &[]);
    assert_eq!(links.unnamed, 0);
    assert_eq!(links.accounts[0].name, links.accounts[1].name);
}
