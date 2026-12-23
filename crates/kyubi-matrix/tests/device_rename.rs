// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the device rename (`kyubi_matrix::account::device`) against
//! matrix-sdk's `MatrixMockServer`: a name that holds a string of the
//! avoid list (the MXID's localpart, the server name, the host name, the
//! OS user name) goes nowhere until the user confirms it, a clean name
//! and a confirmed one each make one `PUT /devices/{deviceId}`, and an
//! empty name is never sent. The host and user names are passed in, so the
//! tests do not depend on the machine. Every identifier is synthetic.

use kyubi_matrix::account::device::{
    Avoided, RenameCommand, RenameError, RenameOutcome, local_names, offered_name, rename,
    rename_reply, rename_step,
};
use kyubi_matrix::account::rows::Keys;
use matrix_sdk::Client;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;

/// The host and user names the tests pass for the machine's.
fn local() -> [String; 2] {
    ["den-host".to_owned(), "osuser".to_owned()]
}

/// A logged-in account whose server answers `expected` renames, and fails
/// the test, when it is dropped, on any other count.
async fn account(expected: u64) -> (MatrixMockServer, Client) {
    let server = MatrixMockServer::new().await;
    Mock::given(method("PUT"))
        .and(path_regex(r"/devices/"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .expect(expected)
        .mount(server.server())
        .await;
    let client = server.client_builder().build().await;
    (server, client)
}

async fn renamed(client: &Client, name: &str, confirmed: bool) -> RenameOutcome {
    let (done, answer) = rename_reply();
    let command = RenameCommand {
        device: None,
        name: name.to_owned(),
        confirmed,
        done,
    };
    rename(client, &Keys::default(), command, local()).await;
    answer.await.unwrap_or(Err(RenameError::NoSession))
}

/// The account's MXID localpart, as the client has it.
fn localpart(client: &Client) -> String {
    client
        .user_id()
        .map_or_default(|user| user.localpart().to_owned())
}

/// A name holding the account's localpart, its host name or its OS user
/// name, in any ASCII case, is refused with what it holds and makes no
/// request; the server's mock expects none.
#[tokio::test]
async fn a_flagged_name_is_not_sent_without_the_users_say() {
    let (_server, client) = account(0).await;
    let mine = format!("{}-laptop", localpart(&client).to_ascii_uppercase());
    for (name, holds) in [
        (mine.as_str(), Avoided::Localpart),
        ("work-DEN-HOST", Avoided::HostName),
        ("osuser-box", Avoided::UserName),
    ] {
        let got = renamed(&client, name, false).await;
        assert!(
            matches!(got, Err(RenameError::Flagged(found)) if found == holds),
            "{name}: {got:?}"
        );
    }
}

/// The same name goes once the user confirms it: one request.
#[tokio::test]
async fn a_confirmed_flagged_name_is_sent_once() {
    let (_server, client) = account(1).await;
    let mine = format!("{}-laptop", localpart(&client));
    assert!(matches!(
        renamed(&client, &mine, false).await,
        Err(RenameError::Flagged(Avoided::Localpart))
    ));
    assert!(matches!(renamed(&client, &mine, true).await, Ok(())));
}

/// A clean name, typed or offered by the generator, goes at once.
#[tokio::test]
async fn a_clean_name_is_sent() {
    let (_server, client) = account(2).await;
    assert!(matches!(
        renamed(&client, "quiet-otter", false).await,
        Ok(())
    ));
    let offered = offered_name();
    assert!(matches!(renamed(&client, &offered, false).await, Ok(())));
}

/// An empty name is never sent, confirmed or not.
#[tokio::test]
async fn an_empty_name_is_never_sent() {
    let (_server, client) = account(0).await;
    for confirmed in [false, true] {
        assert!(matches!(
            renamed(&client, "", confirmed).await,
            Err(RenameError::Empty)
        ));
    }
}

/// Another device of the account's is renamed by its number, and one that
/// no list has named is not.
#[tokio::test]
async fn another_device_is_renamed_by_its_number() {
    let (server, client) = account(1).await;
    let keys = Keys::default();
    let phone = keys.device(matrix_sdk::ruma::device_id!("PHONE"));
    let unknown = kyubi_matrix::account::devices::DeviceKey(phone.0 + 1);
    for (device, sent) in [(phone, true), (unknown, false)] {
        let (done, answer) = rename_reply();
        let command = RenameCommand {
            device: Some(device),
            name: "quiet-otter".to_owned(),
            confirmed: false,
            done,
        };
        rename(&client, &keys, command, local()).await;
        assert_eq!(answer.await.expect("answered").is_ok(), sent);
    }
    let requests = server.server().received_requests().await;
    let renamed = requests.unwrap_or_default();
    let of = renamed.iter().find(|request| request.method == "PUT");
    assert!(of.is_some_and(|request| request.url.path().ends_with("/devices/PHONE")));
}

/// The step before any request: an empty entry of the list flags nothing,
/// and the verdict names the first entry the name holds.
#[test]
fn the_step_names_the_first_entry_held() {
    let avoid = [
        String::new(),
        "hs.test".to_owned(),
        "box".to_owned(),
        "me".to_owned(),
    ];
    assert!(matches!(rename_step("quiet-otter", &avoid, false), Ok(())));
    assert!(matches!(
        rename_step("me-on-box", &avoid, false),
        Err(RenameError::Flagged(Avoided::HostName))
    ));
    assert!(matches!(
        rename_step("HS.TEST", &avoid, false),
        Err(RenameError::Flagged(Avoided::ServerName))
    ));
    assert!(matches!(rename_step("me-on-box", &avoid, true), Ok(())));
}

/// The host and OS user names the actor checks against are the operating
/// system's, as `kyubi-platform` reads them, and both read on the machines
/// the tests run on. The names are not printed.
#[test]
fn the_local_names_are_the_operating_systems() {
    let [host, user] = local_names();
    assert!(!host.is_empty(), "the host name was not read");
    assert!(!user.is_empty(), "the user name was not read");
    let os_host = kyubi_platform::host_name().unwrap_or_default();
    let os_user = kyubi_platform::user_name().unwrap_or_default();
    assert!(host == os_host.trim(), "the host name is not the OS's");
    assert!(user == os_user.trim(), "the user name is not the OS's");
}
