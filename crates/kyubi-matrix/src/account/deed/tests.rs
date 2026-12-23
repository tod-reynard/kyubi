// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the acts that cannot be taken back, against matrix-sdk's
//! `MatrixMockServer` (AE-5, AE-6, AE-8 to AE-12): what goes out, how often
//! and with what. Every identifier is synthetic.

use std::time::Duration;

use kyubi_core::account_edit::{DEACTIVATE_WORD, DeedOutcome, DeedStage};
use matrix_sdk::Client;
use matrix_sdk::ruma::{DeviceId, device_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{DeedAsk, DeedMove, NoDeed, begin, deed_line};
use crate::account::actor::Busy;
use crate::account::devices::DeviceKey;
use crate::account::rows::Keys;

const SIGN_OUT: &str = "/_matrix/client/v3/delete_devices";
const DEACTIVATE: &str = "/_matrix/client/v3/account/deactivate";

fn phone() -> &'static DeviceId {
    device_id!("PHONE")
}

fn tablet() -> &'static DeviceId {
    device_id!("TABLET")
}

struct Rig {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    busy: Busy,
}

/// A deed that runs, seen from the window.
struct Window {
    moves: mpsc::UnboundedSender<DeedMove>,
    stages: mpsc::UnboundedReceiver<DeedStage>,
}

impl Rig {
    async fn new() -> Self {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        Self {
            server,
            client,
            keys: Keys::default(),
            busy: Busy::default(),
        }
    }

    /// Answers the next requests to `to` as listed, each once.
    async fn answers(&self, to: &str, answers: Vec<ResponseTemplate>) {
        for answer in answers {
            Mock::given(method("POST"))
                .and(path(to))
                .respond_with(answer)
                .up_to_n_times(1)
                .mount(self.server.server())
                .await;
        }
    }

    /// The bodies of the requests to `to` so far.
    async fn sent(&self, to: &str) -> Vec<Value> {
        let requests = self.server.server().received_requests().await;
        requests
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path() == to)
            .map(|request| serde_json::from_slice(&request.body).expect("a JSON body"))
            .collect()
    }

    /// The numbers of this device, the phone and the tablet.
    fn listed(&self) -> Vec<DeviceKey> {
        let own = self.client.device_id().expect("logged in");
        [own, phone(), tablet()]
            .map(|device| self.keys.device(device))
            .to_vec()
    }

    fn begin(&self, ask: DeedAsk) -> Result<Window, NoDeed> {
        let (command, mut line) = deed_line(ask);
        let running = begin(&self.client, &self.keys, false, self.busy.clone(), command);
        match (line.begun.try_recv(), running) {
            (Ok(Err(why)), None) => return Err(why),
            (Ok(Ok(())), Some(running)) => drop(tokio::spawn(running.run())),
            _ => panic!("the answer and what runs agree"),
        }
        Ok(Window {
            moves: line.moves,
            stages: line.stages,
        })
    }

    fn sign_out(&self, one: Option<&DeviceId>) -> Result<Window, NoDeed> {
        self.begin(DeedAsk::SignOut {
            listed: self.listed(),
            one: one.map(|device| self.keys.device(device)),
        })
    }
}

impl Window {
    fn act(&self, by_user: DeedMove) {
        self.moves.send(by_user).expect("the deed runs");
    }

    fn confirm(&self, typed: &str) {
        self.confirm_with(typed, false);
    }

    fn confirm_with(&self, typed: &str, erase: bool) {
        self.act(DeedMove::Confirm {
            typed: typed.to_owned(),
            erase,
        });
    }

    async fn stage(&mut self) -> Option<DeedStage> {
        tokio::time::timeout(Duration::from_secs(20), self.stages.recv())
            .await
            .expect("a stage in time")
    }
}

/// A challenge for the password. `errcode` is there once a password was
/// wrong.
fn challenge(errcode: Option<&str>) -> ResponseTemplate {
    let mut body = json!({
        "session": "synthetic-session",
        "flows": [{ "stages": ["m.login.password"] }],
        "params": {},
    });
    if let Some(errcode) = errcode {
        body["errcode"] = errcode.into();
        body["error"] = "wrong".into();
    }
    ResponseTemplate::new(401).set_body_json(body)
}

fn ok() -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({}))
}

/// AE-5, AE-6: all others are the listed ones without this device; the
/// password goes with the challenge's session, and a wrong one is asked for
/// again.
#[tokio::test]
async fn the_others_are_signed_out_with_the_password() {
    let rig = Rig::new().await;
    rig.answers(
        SIGN_OUT,
        vec![challenge(None), challenge(Some("M_FORBIDDEN")), ok()],
    )
    .await;
    let mut window = rig.sign_out(None).expect("it begins");
    assert_eq!(rig.sent(SIGN_OUT).await.len(), 0, "nothing before a yes");

    window.confirm("");
    assert_eq!(window.stage().await, Some(DeedStage::Sent));
    let asked = DeedStage::Password { wrong: false };
    assert_eq!(window.stage().await, Some(asked));
    window.act(DeedMove::password("not it".to_owned()));
    assert_eq!(window.stage().await, Some(DeedStage::SentWithPassword));
    let again = DeedStage::Password { wrong: true };
    assert_eq!(window.stage().await, Some(again));
    window.act(DeedMove::password("synthetic".to_owned()));
    assert_eq!(window.stage().await, Some(DeedStage::SentWithPassword));
    let done = DeedStage::Ended(DeedOutcome::Done);
    assert_eq!(window.stage().await, Some(done));
    assert_eq!(window.stage().await, None, "it has ended");

    let sent = rig.sent(SIGN_OUT).await;
    let devices: Vec<&Value> = sent.iter().map(|body| &body["devices"]).collect();
    assert_eq!(devices, [&json!(["PHONE", "TABLET"]); 3]);
    assert_eq!(sent[0]["auth"], Value::Null);
    for (body, password) in sent[1..].iter().zip(["not it", "synthetic"]) {
        let auth = &body["auth"];
        assert_eq!(auth["type"], "m.login.password");
        assert_eq!(auth["session"], "synthetic-session");
        assert_eq!(auth["password"], password);
        assert_eq!(auth["identifier"]["type"], "m.id.user");
    }
}

/// AE-11: an answer that does not say what happened is told as that, and
/// the request is not sent again by matrix-sdk.
#[tokio::test]
async fn a_lost_answer_is_unknown_and_not_sent_again() {
    for status in [429, 502, 504] {
        let rig = Rig::new().await;
        let gateway = ResponseTemplate::new(status).set_body_string("<html>");
        rig.answers(SIGN_OUT, vec![gateway, ok()]).await;
        let mut window = rig.sign_out(Some(phone())).expect("it begins");
        window.confirm("");
        assert_eq!(window.stage().await, Some(DeedStage::Sent));
        let unknown = DeedStage::Ended(DeedOutcome::Unknown);
        assert_eq!(window.stage().await, Some(unknown), "{status}");
        assert_eq!(
            rig.sent(SIGN_OUT).await,
            [json!({ "devices": ["PHONE"] })],
            "{status}"
        );
    }
}

/// AE-5: this device is not signed out here, and a list that does not have
/// it signs nothing out.
#[tokio::test]
async fn this_device_is_never_signed_out_here() {
    let rig = Rig::new().await;
    let own = rig.client.device_id().expect("logged in").to_owned();
    assert_eq!(rig.sign_out(Some(&own)).err(), Some(NoDeed::OwnChosen));
    let without = DeedAsk::SignOut {
        listed: vec![rig.keys.device(phone()), rig.keys.device(tablet())],
        one: None,
    };
    assert_eq!(rig.begin(without).err(), Some(NoDeed::OwnMissing));
}

/// AE-8: nothing is sent before the word is typed. The request says whether
/// the messages are to be erased, and names no identity server.
#[tokio::test]
async fn an_account_is_deactivated_by_its_word() {
    let rig = Rig::new().await;
    rig.answers(
        DEACTIVATE,
        vec![challenge(None), {
            let left = json!({ "id_server_unbind_result": "no-support" });
            ResponseTemplate::new(200).set_body_json(left)
        }],
    )
    .await;
    let mut window = rig.begin(DeedAsk::Deactivate).expect("it begins");
    // What the box said at a yes that did not count is not kept.
    window.confirm_with("yes", true);
    assert_eq!(window.stage().await, Some(DeedStage::Asked));
    assert_eq!(rig.sent(DEACTIVATE).await.len(), 0);

    window.confirm(DEACTIVATE_WORD);
    assert_eq!(window.stage().await, Some(DeedStage::Sent));
    let asked = DeedStage::Password { wrong: false };
    assert_eq!(window.stage().await, Some(asked));
    window.act(DeedMove::password("synthetic".to_owned()));
    assert_eq!(window.stage().await, Some(DeedStage::SentWithPassword));
    let done = DeedStage::Ended(DeedOutcome::Done);
    assert_eq!(window.stage().await, Some(done));

    let sent = rig.sent(DEACTIVATE).await;
    assert_eq!(sent.len(), 2);
    for body in &sent {
        assert_ne!(body["erase"], json!(true));
        assert_eq!(body.get("id_server"), None);
    }
}

/// The server is asked to hide the messages when the box was ticked at the
/// yes that counted, with and without the password.
#[tokio::test]
async fn the_messages_are_erased_when_the_box_was_ticked() {
    let rig = Rig::new().await;
    rig.answers(DEACTIVATE, vec![challenge(None), ok()]).await;
    let mut window = rig.begin(DeedAsk::Deactivate).expect("it begins");
    window.confirm_with(DEACTIVATE_WORD, true);
    assert_eq!(window.stage().await, Some(DeedStage::Sent));
    let asked = DeedStage::Password { wrong: false };
    assert_eq!(window.stage().await, Some(asked));
    window.act(DeedMove::password("synthetic".to_owned()));
    assert_eq!(window.stage().await, Some(DeedStage::SentWithPassword));
    assert!(window.stage().await.is_some());
    let sent = rig.sent(DEACTIVATE).await;
    assert_eq!(sent.len(), 2);
    for body in &sent {
        assert_eq!(body["erase"], json!(true));
    }
}

/// AE-9: going back while a request is out changes nothing, then or later:
/// the answer counts. Going back before sends nothing.
#[tokio::test]
async fn going_back_counts_only_while_nothing_is_out() {
    let rig = Rig::new().await;
    let slow = challenge(None).set_delay(Duration::from_millis(300));
    rig.answers(SIGN_OUT, vec![slow, ok()]).await;
    let mut window = rig.sign_out(Some(tablet())).expect("it begins");
    assert_eq!(rig.busy.get(), 0, "an open question keeps nobody waiting");
    window.confirm("");
    assert_eq!(window.stage().await, Some(DeedStage::Sent));
    assert_eq!(rig.busy.get(), 1, "a request that is out does");
    window.act(DeedMove::Cancel);
    let asked = DeedStage::Password { wrong: false };
    assert_eq!(window.stage().await, Some(asked));
    window.act(DeedMove::Cancel);
    let cancelled = DeedStage::Ended(DeedOutcome::Cancelled);
    assert_eq!(window.stage().await, Some(cancelled));
    assert_eq!(rig.sent(SIGN_OUT).await.len(), 1);

    let mut other = rig.sign_out(Some(tablet())).expect("it begins");
    other.act(DeedMove::Cancel);
    assert_eq!(other.stage().await, Some(cancelled));
    assert_eq!(rig.sent(SIGN_OUT).await.len(), 1);
}

/// AE-12: an account of a server that manages its accounts on a page of its
/// own sends nothing here.
#[tokio::test]
async fn an_oauth_account_is_edited_on_its_servers_page() {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().logged_in_with_oauth().build().await;
    let rig = Rig {
        server,
        client,
        keys: Keys::default(),
        busy: Busy::default(),
    };
    assert_eq!(rig.sign_out(None).err(), Some(NoDeed::ByPage));
    assert_eq!(rig.begin(DeedAsk::Deactivate).err(), Some(NoDeed::ByPage));
}
