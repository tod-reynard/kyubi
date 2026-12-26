// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the device rename (`kyubi_matrix::account::device`) against
//! matrix-sdk's `MatrixMockServer`: a name that holds a string of the
//! avoid list (the MXID's localpart, the server name, the host name, the
//! OS user name) goes nowhere until the user confirms it, a clean name
//! and a confirmed one each make one `PUT /devices/{deviceId}`, and a name
//! of spaces alone makes none. Taking a name away (D545) is tried against
//! servers that keep the name, drop it, refuse the request without one, are
//! too busy, or stand behind a proxy, with each request counted. Asks are made by
//! the core's dialog, as the window makes them. The host and user names are
//! passed in, so the tests do not depend on the machine. Every identifier is
//! synthetic.

use std::sync::{Arc, LazyLock, Mutex};

use kyubi_core::device_name::{NameAsk, NameDialog, NameFlag, RemovalOutcome};
use kyubi_matrix::account::actor::{self, AccountHandle as _, Command};
use kyubi_matrix::account::device::{
    Avoided, RemoveNameCommand, RenameCommand, RenameError, RenameOutcome, local_names,
    name_dialog, offered_name, remove_name, rename, rename_reply, rename_step,
};
use kyubi_matrix::account::rows::Keys;
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// The account of every test.
static ACCT: LazyLock<AcctId> = LazyLock::new(AcctId::new_random);

/// A dialog of the account past its warning.
fn dialog() -> NameDialog {
    let mut dialog = name_dialog(*ACCT);
    assert!(dialog.go_on());
    dialog
}

/// The ask for `name`, not confirmed.
fn ask(name: &str) -> NameAsk {
    dialog()
        .ask(name.to_owned(), false)
        .expect("a name past the warning is asked about")
}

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

async fn renamed(client: &Client, ask: NameAsk) -> RenameOutcome {
    let (done, answer) = rename_reply();
    let command = RenameCommand {
        device: None,
        ask,
        done,
    };
    rename(client, *ACCT, &Keys::default(), command, local()).await;
    answer.await.unwrap_or(Err(RenameError::NoSession))
}

/// What the flag of a refused rename says the name holds.
fn held(outcome: &RenameOutcome) -> Option<Avoided> {
    match outcome {
        Err(RenameError::Flagged(flag)) => Some(Avoided::of(flag)),
        _ => None,
    }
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
        let got = renamed(&client, ask(name)).await;
        assert_eq!(held(&got), Some(holds), "{name}: {got:?}");
    }
}

/// The same name goes once the user confirms it: one request.
#[tokio::test]
async fn a_confirmed_flagged_name_is_sent_once() {
    let (_server, client) = account(1).await;
    let mine = format!("{}-laptop", localpart(&client));
    let mut dialog = dialog();
    let first = dialog.ask(mine.clone(), false).expect("an ask");
    let flag: NameFlag = match renamed(&client, first).await {
        Err(RenameError::Flagged(flag)) => flag,
        other => panic!("not flagged: {other:?}"),
    };
    assert_eq!(Avoided::of(&flag), Avoided::Localpart);
    assert!(dialog.flagged(flag));
    let again = dialog.ask(mine, true).expect("an ask");
    assert!(matches!(renamed(&client, again).await, Ok(())));
}

/// A clean name, typed or offered by the generator, goes at once.
#[tokio::test]
async fn a_clean_name_is_sent() {
    let (_server, client) = account(2).await;
    for name in ["quiet-otter", &offered_name()] {
        assert!(matches!(renamed(&client, ask(name)).await, Ok(())));
    }
}

/// A name of spaces alone, one that is too long and one of another
/// account's dialog are not sent, and the first two refusals say what to do.
#[tokio::test]
async fn a_name_that_is_none_or_too_long_is_never_sent() {
    let (_server, client) = account(0).await;
    let blank = renamed(&client, ask("   ")).await;
    let blank = blank.expect_err("spaces alone are refused");
    assert_eq!(blank.name(), "blank");
    assert!(blank.to_string().contains("leave the field empty"));
    let long = renamed(&client, ask(&"q".repeat(65))).await;
    let long = long.expect_err("65 bytes are refused");
    assert_eq!(long.name(), "too_long");
    assert!(long.to_string().contains("shorter"));
    let mut other = name_dialog(AcctId::new_random());
    assert!(other.go_on());
    let theirs = other.ask("quiet-otter".to_owned(), false).expect("an ask");
    let theirs = renamed(&client, theirs).await;
    assert!(matches!(theirs, Err(RenameError::OtherAccount)));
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
            ask: ask("quiet-otter"),
            done,
        };
        rename(&client, *ACCT, &keys, command, local()).await;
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
    let holds = |name: &str| match rename_step(ask(name), *ACCT, &avoid) {
        Ok(permit) => {
            assert_eq!(permit.name(), name);
            None
        }
        Err(RenameError::Flagged(flag)) => Some(Avoided::of(&flag)),
        Err(other) => panic!("{name}: {other}"),
    };
    assert_eq!(holds("quiet-otter"), None);
    assert_eq!(holds("me-on-box"), Some(Avoided::HostName));
    assert_eq!(holds("HS.TEST"), Some(Avoided::ServerName));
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

/// What a server does with a rename that holds no name.
#[derive(Clone, Copy)]
enum Without {
    /// Leaves the name as it was, as the spec says.
    Keeps,
    /// Takes the name away.
    Drops,
    /// Refuses it with a Matrix error of this status.
    Refuses(u16),
    /// A proxy before it answers with a page of its own and this status.
    Proxy(u16),
}

/// A homeserver with one device, which has a name or none.
struct OneDevice {
    without: Without,
    name: Mutex<Option<String>>,
    /// How many times the device is still read before reads fail.
    reads: Mutex<usize>,
    /// Each request, as `read` or the body of the rename.
    seen: Mutex<Vec<Value>>,
}

impl OneDevice {
    fn answer(&self, request: &Request) -> ResponseTemplate {
        let mut name = self.name.lock().unwrap();
        if request.method.as_str() == "GET" {
            self.seen.lock().unwrap().push(json!("read"));
            let mut reads = self.reads.lock().unwrap();
            if *reads == 0 {
                return ResponseTemplate::new(502).set_body_string("<html>");
            }
            *reads -= 1;
            let mut device = json!({ "device_id": "PHONE" });
            if let Some(name) = name.as_ref() {
                device["display_name"] = json!(name);
            }
            return ResponseTemplate::new(200).set_body_json(device);
        }
        let body: Value = serde_json::from_slice(&request.body).expect("a rename is JSON");
        self.seen.lock().unwrap().push(body.clone());
        let done = ResponseTemplate::new(200).set_body_json(json!({}));
        if let Some(to) = body.get("display_name") {
            *name = to.as_str().map(ToOwned::to_owned);
            return done;
        }
        match self.without {
            Without::Keeps => done,
            Without::Drops => {
                *name = None;
                done
            }
            Without::Refuses(status) => ResponseTemplate::new(status).set_body_json(json!({
                "errcode": if status == 429 { "M_LIMIT_EXCEEDED" } else { "M_MISSING_PARAM" },
                "error": "no",
            })),
            Without::Proxy(status) => ResponseTemplate::new(status).set_body_string("<html>"),
        }
    }
}

/// Takes the name of a device away that is called `name`, at a server that
/// answers as `without` says and to `reads` reads, and returns what came of
/// it and each request the server saw.
async fn taken_away(
    without: Without,
    name: Option<&str>,
    reads: usize,
) -> (RemovalOutcome, Vec<Value>) {
    let server = MatrixMockServer::new().await;
    let device = Arc::new(OneDevice {
        without,
        name: Mutex::new(name.map(ToOwned::to_owned)),
        reads: Mutex::new(reads),
        seen: Mutex::default(),
    });
    let answers = Arc::clone(&device);
    Mock::given(path_regex(r"/devices/PHONE$"))
        .respond_with(move |request: &Request| answers.answer(request))
        .mount(server.server())
        .await;
    let client = server.client_builder().build().await;
    let keys = Keys::default();
    let phone = keys.device(matrix_sdk::ruma::device_id!("PHONE"));
    let mut dialog = dialog();
    assert!(dialog.propose_removal());
    let (done, answer) = oneshot::channel();
    let command = RemoveNameCommand {
        device: Some(phone),
        ask: dialog.confirm_removal().expect("the question was open"),
        done,
    };
    remove_name(&client, *ACCT, &keys, command).await;
    let seen = device.seen.lock().unwrap().clone();
    (answer.await.expect("answered"), seen)
}

/// Taking a name away ends in no name where the server has a way to it, in
/// a blank one where it has none, and sends the blank one only after the
/// server itself answered the rename without a name (D545).
#[tokio::test]
async fn a_name_is_taken_away_as_far_as_the_server_can() {
    let read = || json!("read");
    let (without, blank) = (json!({}), json!({ "display_name": "" }));
    let short = || vec![read(), without.clone(), read()];
    let long = || vec![read(), without.clone(), read(), blank.clone(), read()];
    let named = Some("old-laptop");
    let cases = [
        // Synapse and tuwunel; continuwuity.
        (
            Without::Keeps,
            named,
            9,
            RemovalOutcome::EmptyName { already: false },
            long(),
        ),
        (
            Without::Drops,
            named,
            9,
            RemovalOutcome::NoName { already: false },
            short(),
        ),
        // The server's own refusal goes on, anything else does not.
        (
            Without::Refuses(400),
            named,
            9,
            RemovalOutcome::EmptyName { already: false },
            long(),
        ),
        (
            Without::Refuses(429),
            named,
            9,
            RemovalOutcome::StillNamed,
            short(),
        ),
        (
            Without::Proxy(403),
            named,
            9,
            RemovalOutcome::StillNamed,
            short(),
        ),
        (
            Without::Proxy(502),
            named,
            9,
            RemovalOutcome::StillNamed,
            short(),
        ),
        // Spaces alone are a name.
        (
            Without::Drops,
            Some("  "),
            9,
            RemovalOutcome::NoName { already: false },
            short(),
        ),
        // Nothing to take away.
        (
            Without::Keeps,
            None,
            9,
            RemovalOutcome::NoName { already: true },
            vec![read()],
        ),
        (
            Without::Keeps,
            Some(""),
            9,
            RemovalOutcome::EmptyName { already: true },
            vec![read()],
        ),
        // Reads that fail: nothing is sent after one.
        (
            Without::Keeps,
            named,
            0,
            RemovalOutcome::NotSent,
            vec![read()],
        ),
        (Without::Keeps, named, 1, RemovalOutcome::Unknown, short()),
        (Without::Keeps, named, 2, RemovalOutcome::Unknown, long()),
    ];
    for (at, (without, name, reads, outcome, requests)) in cases.into_iter().enumerate() {
        let (got, seen) = taken_away(without, name, reads).await;
        assert_eq!(got, outcome, "case {at}");
        assert_eq!(seen, requests, "case {at}");
    }
}

/// An ask of another account's dialog takes nothing away and asks nothing.
#[tokio::test]
async fn another_accounts_answer_takes_no_name_away() {
    let (_server, client) = account(0).await;
    let mut dialog = dialog();
    assert!(dialog.propose_removal());
    let (done, answer) = oneshot::channel();
    let command = RemoveNameCommand {
        device: None,
        ask: dialog.confirm_removal().expect("the question was open"),
        done,
    };
    remove_name(&client, AcctId::new_random(), &Keys::default(), command).await;
    assert_eq!(answer.await, Ok(RemovalOutcome::NotSent));
}

/// An account's actor carries out removals and renames in the order they
/// were asked for, though each runs beside its other work: a name typed
/// after a removal was asked for is the one that stays (D545). Several
/// rounds, since tasks that began in either order would often do it right.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_typed_after_a_removal_stays() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(json!({ "pos": "0" }))
        .mount()
        .await;
    let device = Arc::new(OneDevice {
        without: Without::Keeps,
        name: Mutex::new(Some("old-laptop".to_owned())),
        reads: Mutex::new(usize::MAX),
        seen: Mutex::default(),
    });
    let answers = Arc::clone(&device);
    Mock::given(path_regex(r"/devices/ALICEDEV$"))
        .respond_with(move |request: &Request| answers.answer(request))
        .mount(server.server())
        .await;
    let (client, writer, dir) = super::own_accounts::alice(&server).await;
    let acct = writer.acct;
    let (handle, _events) = actor::start(acct, client, writer)
        .await
        .expect("the actor starts");
    let mut removals = name_dialog(acct);
    assert!(removals.go_on());
    for round in 0..20 {
        assert!(removals.propose_removal());
        let (done, removed) = oneshot::channel();
        let remove = RemoveNameCommand {
            device: None,
            ask: removals.confirm_removal().expect("the question was open"),
            done,
        };
        let mut naming = name_dialog(acct);
        assert!(naming.go_on());
        let name = format!("calm-owl-{round}");
        let (done, renamed) = rename_reply();
        let rename = RenameCommand {
            device: None,
            ask: naming.ask(name.clone(), false).expect("an ask"),
            done,
        };
        handle
            .command(Command::RemoveDeviceName(remove))
            .and_then(|()| handle.command(Command::RenameDevice(rename)))
            .expect("the actor runs");
        assert_eq!(
            removed.await,
            Ok(RemovalOutcome::EmptyName { already: false }),
            "round {round}"
        );
        assert!(matches!(renamed.await, Ok(Ok(()))), "round {round}");
        assert_eq!(*device.name.lock().unwrap(), Some(name), "round {round}");
        assert!(removals.removal_failed(), "ready for the next round");
    }
    drop(handle);
    let _removed = std::fs::remove_dir_all(dir);
}
