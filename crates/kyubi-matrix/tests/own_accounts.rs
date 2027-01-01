// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! No interactive verification between two of the user's own accounts
//! ([accounts-and-crypto.md, Cross-verifying own accounts](../../../docs/accounts-and-crypto.md#cross-verifying-own-accounts-optional-off);
//! KV-13 to KV-16 of
//! [verification.md §25](../../../docs/verification.md#25-verification-actions)).
//!
//! The first tests are the independent check D77 asks for, written by
//! neither Verus role: their expected values come from the design's rule
//! and TODO.md's item ("Refuse interactive verification between own
//! accounts"), and for an invitation, which is asked about, from D821 and
//! §25's words (KV-23 to KV-25), computed here with the standard library's own comparison
//! and search, never from the core's specification functions. The last
//! drives an account's actor against `MatrixMockServer`: a request to
//! another account of the user is refused and nothing reaches the
//! homeserver, while a request to anyone else goes on. Every user ID is
//! synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::egress::Stage;
use kyubi_core::key_pool::AcctId as CoreAcct;
use kyubi_core::key_verification::{
    FlowAction, FlowStep, Party, PartyKind, Reach, ReachQuestion, ReachStep, RequestStep,
    allowed_with, party, permits_with, reach, request_permit,
};
use kyubi_core::network::Environment;
use kyubi_matrix::account::actor::{self, AccountHandle as _, Command, Options, SessionWriter};
use kyubi_matrix::account::crypto::{CryptoError, FlowOutcome, OtherUser, flow_reply};
use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_matrix::account::{AccountDirs, ClientSpec, build_client, url_parts};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, SecretStore, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::ruma::{UserId, owned_device_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{body_string_contains, method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use matrix_sdk::{Client, SessionMeta, SessionTokens};

/// Four user IDs; the first two differ only in the case of one letter.
const USERS: [&str; 4] = [
    "@ann:hs.test",
    "@Ann:hs.test",
    "@bob:hs.test",
    "@cy:other.test",
];

/// Every list of up to three of [`USERS`], in every order and with
/// repeats: 1 + 4 + 16 + 64 lists.
fn lists() -> Vec<Vec<&'static str>> {
    let mut all: Vec<Vec<&'static str>> = vec![Vec::new()];
    let mut last: Vec<Vec<&'static str>> = vec![Vec::new()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for list in &last {
            for user in USERS {
                let mut longer = list.clone();
                longer.push(user);
                next.push(longer);
            }
        }
        all.extend(next.iter().cloned());
        last = next;
    }
    all
}

/// Who the other user is, from the design's words: the account's own user,
/// whatever the list; a user kyubi cannot place while the list was not read;
/// one of the user's accounts when the list holds the ID; anyone else. That
/// IDs are compared byte for byte is a reading (Q258).
fn expected(account: &str, other: &str, own: Option<&[&str]>) -> &'static str {
    if account.as_bytes() == other.as_bytes() {
        "same_user"
    } else {
        match own {
            None => "unread",
            Some(list) if list.contains(&other) => "own_account",
            Some(_) => "other",
        }
    }
}

fn name(who: PartyKind) -> &'static str {
    match who {
        PartyKind::SameUser => "same_user",
        PartyKind::OwnAccount => "own_account",
        PartyKind::Unread => "unread",
        PartyKind::Other => "other",
    }
}

/// Every step a permit is asked for, with every step it could be spent on.
const STEP_PAIRS: [(RequestStep, RequestStep); 9] = {
    use RequestStep::{DirectRoom, KeyQuery, Request};
    [
        (KeyQuery, KeyQuery),
        (KeyQuery, DirectRoom),
        (KeyQuery, Request),
        (DirectRoom, KeyQuery),
        (DirectRoom, DirectRoom),
        (DirectRoom, Request),
        (Request, KeyQuery),
        (Request, DirectRoom),
        (Request, Request),
    ]
};

/// KV-13, KV-14, KV-17: every account and other user of [`USERS`] against every
/// list and a list that was not read. The party is the expected one, and a
/// request is permitted exactly for the account's own user and for anyone
/// else, the permit naming the user asked about.
#[test]
fn every_pair_against_every_list() {
    let (asking, another) = (CoreAcct::new(1), CoreAcct::new(2));
    let mut lists: Vec<Option<Vec<&str>>> = lists().into_iter().map(Some).collect();
    lists.push(None);
    let mut checked = 0;
    for account in USERS {
        for other in USERS {
            for list in &lists {
                let bytes: Option<Vec<&[u8]>> = list
                    .as_ref()
                    .map(|l| l.iter().map(|u| u.as_bytes()).collect());
                let own = bytes.as_deref();
                let want = expected(account, other, list.as_deref());
                let got = name(party(account.as_bytes(), other.as_bytes(), own).kind());
                assert_eq!(got, want, "{account} and {other} with {list:?}");
                let permitted = matches!(want, "same_user" | "other");
                for (asked, taken) in STEP_PAIRS {
                    for actor in [asking, another] {
                        let permit = request_permit(
                            asking,
                            account.as_bytes(),
                            other.as_bytes(),
                            own,
                            asked,
                        );
                        assert_eq!(
                            permit.is_some(),
                            permitted,
                            "{account} asks {other}, {list:?}"
                        );
                        let Some(permit) = permit else { continue };
                        // KV-17: good for the account that asked and the
                        // step it asked for, and for nothing else.
                        let good = actor == asking && asked == taken;
                        let user = permit.spend(actor, taken);
                        assert_eq!(user, good.then_some(other.as_bytes()), "the permit's user");
                    }
                }
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 4 * 4 * 86, "every pair against every list");
}

/// The steps that link two accounts, each after the one before it.
const fn reach_step_after(step: Option<ReachStep>) -> Option<ReachStep> {
    match step {
        None => Some(ReachStep::Invite),
        Some(ReachStep::Invite) => Some(ReachStep::DirectChat),
        Some(ReachStep::DirectChat) => None,
    }
}

fn reach_steps() -> Vec<ReachStep> {
    std::iter::successors(reach_step_after(None), |step| reach_step_after(Some(*step))).collect()
}

/// What a question says, in values the tests compare themselves.
type Asked = (u8, &'static str, &'static str, bool);

const fn reach_name(step: ReachStep) -> &'static str {
    match step {
        ReachStep::Invite => "invite",
        ReachStep::DirectChat => "direct chat",
    }
}

/// D821 and KV-23 to KV-25, from their words: an invitation or a direct chat
/// asks where the other user is another account of the user's, or where
/// nobody can tell; a yes to exactly that question lets it go, and no other
/// yes does; and what goes serves the account and the step it was asked for.
#[test]
fn an_own_account_is_reached_after_a_yes_to_that_question() {
    let accounts = [1_u8, 2];
    let steps = reach_steps();
    assert_eq!(steps.len(), 2);
    let mut answers: Vec<Option<(u8, &'static str, ReachStep, bool)>> = vec![None];
    for account in accounts {
        for other in USERS {
            for step in &steps {
                answers.extend([false, true].map(|unread| Some((account, other, *step, unread))));
            }
        }
    }
    assert_eq!(answers.len(), 1 + 2 * 4 * 2 * 2);
    let mut lists: Vec<Option<Vec<&str>>> = lists().into_iter().map(Some).collect();
    lists.push(None);
    let (mut asked_about, mut went) = (0, 0);
    for account in USERS {
        for other in USERS {
            for list in &lists {
                let bytes: Option<Vec<&[u8]>> = list
                    .as_ref()
                    .map(|l| l.iter().map(|u| u.as_bytes()).collect());
                for step in &steps {
                    let needed: Option<Asked> = match list {
                        _ if account == other => None,
                        None => Some((1, other, reach_name(*step), true)),
                        Some(own) if own.contains(&other) => {
                            Some((1, other, reach_name(*step), false))
                        }
                        Some(_) => None,
                    };
                    for yes in &answers {
                        let said = yes.map(|(a, u, s, unread)| (a, u, reach_name(s), unread));
                        let goes = needed.is_none() || said == needed;
                        for (actor, taken) in accounts
                            .into_iter()
                            .flat_map(|a| steps.iter().map(move |s| (a, *s)))
                        {
                            let answer = reach(
                                CoreAcct::new(1),
                                account.as_bytes(),
                                other.as_bytes(),
                                bytes.as_deref(),
                                *step,
                                yes.map(|(a, u, s, unread)| ReachQuestion {
                                    account: CoreAcct::new(u128::from(a)),
                                    other: u.as_bytes(),
                                    step: s,
                                    unread,
                                }),
                            );
                            let at = || format!("{account} to {other}, {list:?}, {said:?}");
                            match answer {
                                Reach::Goes(permit) => {
                                    assert!(goes, "{}", at());
                                    let good = actor == 1 && reach_name(taken) == reach_name(*step);
                                    let user =
                                        permit.spend(CoreAcct::new(u128::from(actor)), taken);
                                    assert_eq!(user, good.then_some(other.as_bytes()), "{}", at());
                                    went += 1;
                                }
                                Reach::Asks(question) => {
                                    assert!(!goes, "{}", at());
                                    let (_, _, name, unread) = needed.expect("a question");
                                    assert_eq!(question.account, CoreAcct::new(1));
                                    assert_eq!(question.other, other.as_bytes());
                                    assert_eq!(reach_name(question.step), name);
                                    assert_eq!(question.unread, unread, "{}", at());
                                    asked_about += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(asked_about + went, 4 * 4 * 86 * 2 * 33 * 4);
    assert!(asked_about > 0 && went > asked_about / 33);
}

/// The two IDs that differ only in the case of a letter are two users: on
/// a list that holds one of them, the other is someone else.
#[test]
fn a_user_id_is_compared_byte_for_byte() {
    let list: [&[u8]; 2] = [b"@ann:hs.test", b"@bob:hs.test"];
    let who = party(b"@bob:hs.test", b"@Ann:hs.test", Some(&list));
    assert_eq!(name(who.kind()), "other");
    let who = party(b"@bob:hs.test", b"@ann:hs.test", Some(&list));
    assert_eq!(name(who.kind()), "own_account");
    // Nor is one whose ID begins with one of the list, or ends it.
    for near in [&b"@ann:hs.test:8448"[..], b"@ann:hs.tes", b"@joann:hs.test"] {
        let who = party(b"@bob:hs.test", near, Some(&list));
        assert_eq!(name(who.kind()), "other");
    }
}

/// A party of this kind, as `party` answers one: `Party` is made nowhere
/// else.
fn a_party(kind: PartyKind) -> Party {
    let (ann, bob): (&[u8], &[u8]) = (b"@ann:hs.test", b"@bob:hs.test");
    let own: [&[u8]; 1] = [bob];
    let who = match kind {
        PartyKind::SameUser => party(ann, ann, None),
        PartyKind::OwnAccount => party(ann, bob, Some(&own)),
        PartyKind::Unread => party(ann, bob, None),
        PartyKind::Other => party(ann, bob, Some(&[])),
    };
    assert_eq!(name(who.kind()), name(kind));
    who
}

/// Every step of a flow, as KV-1's table in verification.md gives its
/// actions, with the rows for another of the user's accounts written out:
/// `Cancel` at every step that has not ended, nothing else.
#[expect(
    clippy::match_same_arms,
    reason = "the table is written out row by row, as verification.md gives it"
)]
fn table(step: FlowStep, own: bool) -> &'static [FlowAction] {
    use FlowAction::{Accept, AcceptSas, Cancel, Confirm, StartSas};
    match (step, own) {
        (FlowStep::SasDone | FlowStep::Done | FlowStep::Cancelled, _) => &[],
        (_, true) => &[Cancel],
        (FlowStep::Requested, false) => &[Accept, Cancel],
        (FlowStep::Ready, false) => &[StartSas, Cancel],
        (FlowStep::SasStarted, false) => &[AcceptSas, Cancel],
        (FlowStep::Emoji { shown: true }, false) => &[Confirm, Cancel],
        (
            FlowStep::Created
            | FlowStep::OtherMethod
            | FlowStep::SasCreated
            | FlowStep::SasAccepted
            | FlowStep::Emoji { shown: false }
            | FlowStep::Confirmed,
            false,
        ) => &[Cancel],
    }
}

const STEPS: [FlowStep; 13] = [
    FlowStep::Created,
    FlowStep::Requested,
    FlowStep::Ready,
    FlowStep::OtherMethod,
    FlowStep::SasCreated,
    FlowStep::SasStarted,
    FlowStep::SasAccepted,
    FlowStep::Emoji { shown: true },
    FlowStep::Emoji { shown: false },
    FlowStep::Confirmed,
    FlowStep::SasDone,
    FlowStep::Done,
    FlowStep::Cancelled,
];

const ACTIONS: [FlowAction; 5] = [
    FlowAction::Accept,
    FlowAction::StartSas,
    FlowAction::AcceptSas,
    FlowAction::Confirm,
    FlowAction::Cancel,
];

/// KV-15, KV-16: every step, action and party against the table. With
/// another of the user's accounts, and with a user kyubi cannot tell from
/// one, a flow takes `Cancel` alone; with the account's own user and
/// anyone else, KV-1's row. The panel's set and the actor's answer agree.
#[test]
fn every_step_action_and_party_against_the_table() {
    for step in STEPS {
        for kind in [
            PartyKind::SameUser,
            PartyKind::OwnAccount,
            PartyKind::Unread,
            PartyKind::Other,
        ] {
            let own = matches!(kind, PartyKind::OwnAccount | PartyKind::Unread);
            let row = table(step, own);
            let set = allowed_with(step, &a_party(kind));
            for action in ACTIONS {
                let want = row.contains(&action);
                assert_eq!(
                    permits_with(step, action, a_party(kind)),
                    want,
                    "{} {} {}",
                    step_name(step),
                    action_name(action),
                    name(kind)
                );
                assert_eq!(set.has(action), want, "the panel's set agrees");
            }
        }
    }
}

fn step_name(step: FlowStep) -> &'static str {
    match step {
        FlowStep::Created => "created",
        FlowStep::Requested => "requested",
        FlowStep::Ready => "ready",
        FlowStep::OtherMethod => "other_method",
        FlowStep::SasCreated => "sas_created",
        FlowStep::SasStarted => "sas_started",
        FlowStep::SasAccepted => "sas_accepted",
        FlowStep::Emoji { shown: true } => "emoji_shown",
        FlowStep::Emoji { shown: false } => "emoji_not_shown",
        FlowStep::Confirmed => "confirmed",
        FlowStep::SasDone => "sas_done",
        FlowStep::Done => "done",
        FlowStep::Cancelled => "cancelled",
    }
}

fn action_name(action: FlowAction) -> &'static str {
    match action {
        FlowAction::Accept => "accept",
        FlowAction::StartSas => "start_sas",
        FlowAction::AcceptSas => "accept_sas",
        FlowAction::Confirm => "confirm",
        FlowAction::Cancel => "cancel",
    }
}

/// A restored client of `@alice:hs.test` on `server`, with its session
/// writer and its temporary directory.
pub(crate) async fn alice(
    server: &MatrixMockServer,
) -> (Client, SessionWriter, std::path::PathBuf) {
    let mut raw = [0u8; 8];
    getrandom::fill(&mut raw).expect("randomness");
    let dir = std::env::temp_dir().join(format!(
        "kyubi-t0-own-accounts-{:016x}",
        u64::from_le_bytes(raw)
    ));
    let acct = AcctId::new_random();
    let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
    let key = StoreKey::create(&store, acct).expect("store key");
    let dirs = AccountDirs::new(&dir.join("data"), &dir.join("cache"), acct);
    let uri = server.uri();
    let harness = [url_parts(&uri, "harness").expect("harness URL")];
    let spec = ClientSpec {
        homeserver: &uri,
        network: &NetworkPolicy::Direct,
        stage: Stage::Account,
        env: Environment::Plain,
        harness: &harness,
        dirs: &dirs,
        store_key: &key,
        socks: None,
        tor: None,
        ipv4_only: false,
        require_tor: false,
        detect_environment: true,
        key_exchange: kyubi_matrix::account::KeyExchange::default(),
        backup_download: kyubi_matrix::account::BackupDownload::Once,
        receive_from: kyubi_matrix::account::ReceiveFrom::CrossSignedOrLegacy,
        send_to: kyubi_matrix::account::SendTo::CrossSignedDevices,
        threading: kyubi_matrix::account::Threading::Off,
        versions: kyubi_matrix::account::Versions::Discover,
    };
    let client = build_client(&spec).await.expect("build");
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@alice:hs.test").to_owned(),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "TOKEN".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .expect("restore");
    let writer = SessionWriter {
        store: Arc::new(store) as Arc<dyn SecretStore>,
        data: dir.join("data"),
        acct,
        key: Arc::new(key),
    };
    (client, writer, dir)
}

/// The TODO item's actor test: `@alice` and `@bob` are two accounts of the
/// user, in two profiles (D821). Alice's request to Bob is refused with `OwnAccount` and no key
/// query for Bob reaches the homeserver; her request to `@carol`, who is no
/// account of the user, goes on to the key query (and ends at
/// `NoIdentity`, since the mock knows no keys).
#[tokio::test(flavor = "multi_thread")]
async fn a_request_between_two_accounts_of_the_user_is_refused() {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
        .mock_sliding_sync()
        .ok_json(serde_json::json!({ "pos": "0" }))
        .mount()
        .await;
    let empty_keys = ResponseTemplate::new(200).set_body_json(serde_json::json!({
        "device_keys": {},
        "failures": {}
    }));
    Mock::given(method("POST"))
        .and(path_regex(r"/keys/query$"))
        .and(body_string_contains("@bob:hs.test"))
        .respond_with(empty_keys.clone())
        .expect(0)
        .named("a key query for the other account")
        .mount(server.server())
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"/keys/query$"))
        .and(body_string_contains("@carol:hs.test"))
        .respond_with(empty_keys.clone())
        .expect(1..)
        .named("a key query for another user")
        .mount(server.server())
        .await;
    Mock::given(method("POST"))
        .and(path_regex(r"/keys/query$"))
        .respond_with(empty_keys)
        .mount(server.server())
        .await;
    let (client, writer, dir) = alice(&server).await;
    let own = OwnUsers::new();
    own.record(writer.acct, "default", user_id!("@alice:hs.test"));
    own.record(AcctId::new_random(), "another", user_id!("@bob:hs.test"));
    let options = Options {
        own_users: Some(own.profile("default")),
        linked: None,
        ..Options::default()
    };
    let (handle, _events) = actor::start_with(writer.acct, client, writer, options)
        .await
        .expect("the actor starts");
    let ask = |user: &str| {
        let (done, answer) = flow_reply();
        let user = UserId::parse(user).expect("a user ID");
        handle
            .command(Command::RequestVerification {
                user: OtherUser(user),
                done,
            })
            .expect("the actor runs");
        answer
    };
    let within = Duration::from_secs(30);
    let to_bob: FlowOutcome = tokio::time::timeout(within, ask("@bob:hs.test"))
        .await
        .expect("answered in time")
        .expect("answered");
    assert!(
        matches!(to_bob, Err(CryptoError::OwnAccount)),
        "the request to another account of the user is refused: {to_bob:?}"
    );
    let to_carol: FlowOutcome = tokio::time::timeout(within, ask("@carol:hs.test"))
        .await
        .expect("answered in time")
        .expect("answered");
    assert!(
        matches!(to_carol, Err(CryptoError::NoIdentity)),
        "the request to anyone else goes on to the key query: {to_carol:?}"
    );
    let (done, stopped) = tokio::sync::oneshot::channel();
    handle
        .command(Command::Stop { done })
        .expect("the actor runs");
    stopped.await.expect("the actor stopped");
    // The mocks' expectations are checked when the server drops.
    drop(server);
    let _removed = std::fs::remove_dir_all(dir);
}
