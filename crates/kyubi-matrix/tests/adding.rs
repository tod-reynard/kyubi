// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Adding an account through the account manager
//! (`kyubi_matrix::account::adding`; accounts-and-crypto.md, Adding an
//! account; D310, D311): the login through the browser by single sign-on
//! and by OAuth, with the answer on the loopback address and pasted, the
//! stop at each stage, and the proxy and Tor policies' refusals.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kyubi_core::add_account::{Left, PageStep};
use kyubi_matrix::account::actor::AccountEvent;
use kyubi_matrix::account::login::CLIENT_URI;
use kyubi_matrix::account::manager::{
    AddFailed, AddFailure, AddNews, AddRun, LoginBy, Manager, NewLogin, Started,
};
use kyubi_matrix::storage::{AccountBook, DEFAULT_PROFILE, NetworkPolicy, StoredSession};
use matrix_sdk::reqwest::Url;
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::restore::{MemoryStore, Temp, manager, run, step, stop};

/// A homeserver that takes logins, with what the login leaves for the
/// account's start.
struct Server {
    mock: MatrixMockServer,
    logins: Arc<AtomicUsize>,
    logouts: Arc<AtomicUsize>,
}

/// The logins a server lists.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lists {
    Password,
    Sso,
    OAuth,
}

impl Server {
    async fn new(lists: Lists) -> Self {
        Self::slow(lists, Duration::ZERO).await
    }

    /// A server that answers a login after `delay`.
    async fn slow(lists: Lists, delay: Duration) -> Self {
        let mock = MatrixMockServer::new().await;
        mock.mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        mock.mock_who_am_i().ok().mount().await;
        let logins = Arc::new(AtomicUsize::new(0));
        let logouts = Arc::new(AtomicUsize::new(0));
        let flows = match lists {
            Lists::Password | Lists::OAuth => json!([{ "type": "m.login.password" }]),
            Lists::Sso => json!([{ "type": "m.login.password" }, { "type": "m.login.sso" }]),
        };
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/login"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "flows": flows })))
            .mount(mock.server())
            .await;
        let counted = Arc::clone(&logins);
        Mock::given(method("POST"))
            .and(path("/_matrix/client/v3/login"))
            .respond_with(move |_: &Request| {
                counted.fetch_add(1, Ordering::SeqCst);
                ResponseTemplate::new(200)
                    .set_body_json(json!({
                        "user_id": "@example:localhost",
                        "access_token": "synthetic-token",
                        "device_id": "SYNTHETIC"
                    }))
                    .set_delay(delay)
            })
            .mount(mock.server())
            .await;
        let counted = Arc::clone(&logouts);
        Mock::given(method("POST"))
            .and(path_regex("^(/_matrix/client/v3/logout|/oauth2/revoke)$"))
            .respond_with(move |_: &Request| {
                counted.fetch_add(1, Ordering::SeqCst);
                ResponseTemplate::new(200).set_body_json(json!({}))
            })
            .mount(mock.server())
            .await;
        // What a server answers for an endpoint it does not have.
        Mock::given(path_regex("auth_metadata$"))
            .respond_with(ResponseTemplate::new(404).set_body_json(json!({
                "errcode": "M_UNRECOGNIZED",
                "error": "synthetic"
            })))
            .with_priority(9)
            .mount(mock.server())
            .await;
        if lists == Lists::OAuth {
            let oauth = mock.oauth();
            oauth.mock_server_metadata().ok().mount().await;
            oauth.mock_registration().ok().mount().await;
            oauth.mock_token().ok().mount().await;
        }
        Self {
            mock,
            logins,
            logouts,
        }
    }

    /// The bodies of the requests sent to `wanted`.
    async fn bodies(&self, wanted: &str) -> Vec<Vec<u8>> {
        self.mock
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|r| r.method.as_str() == "POST" && r.url.path() == wanted)
            .map(|r| r.body)
            .collect()
    }
}

/// One add and the places it leaves things in.
struct Added {
    temp: Temp,
    store: Arc<MemoryStore>,
    run: AddRun,
}

fn begin(server: &Server, user: &str, how: LoginBy) -> Added {
    begin_managed(server, user, how).1
}

/// [`begin`], with the account manager that runs the add.
fn begin_managed(server: &Server, user: &str, how: LoginBy) -> (Manager, Added) {
    let temp = Temp::new("adding");
    let store = Arc::new(MemoryStore::default());
    let homeserver = server.mock.uri();
    let manager = manager(&temp, &store, std::slice::from_ref(&homeserver));
    let run = manager.add(NewLogin {
        homeserver,
        user: user.to_owned(),
        how,
        profile: DEFAULT_PROFILE.to_owned(),
        network: NetworkPolicy::Direct,
    });
    (manager, Added { temp, store, run })
}

fn password() -> LoginBy {
    LoginBy::Password("synthetic".to_owned())
}

impl Added {
    async fn page(&mut self) -> (Url, PageStep) {
        match step("the login page is ready", self.run.news.recv()).await {
            Some(AddNews::Page { address, step }) => {
                (Url::parse(&address).expect("the page's address"), step)
            }
            _ => unreachable!("the add ended without a page"),
        }
    }

    async fn end(&mut self) -> Result<Started, AddFailed> {
        step("the add ends", &mut self.run.outcome)
            .await
            .expect("answered")
    }

    /// Nothing of the account is left on this machine.
    fn assert_no_trace(&self) {
        let book = AccountBook::open(self.store.as_ref(), &self.temp.data()).expect("book");
        assert_eq!(book.registry().expect("registry").accounts.len(), 0);
        assert_eq!(
            self.store.entries.lock().unwrap().len(),
            1,
            "the state key alone"
        );
        for root in [self.temp.data(), self.temp.cache()] {
            let left = std::fs::read_dir(root.join("accounts")).map_or(0, Iterator::count);
            assert_eq!(left, 0, "no directory of the account");
        }
    }
}

/// The value of `name` in the query of `url`.
fn query(url: &Url, name: &str) -> String {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .expect("the query has it")
}

/// What the browser of a user who was let in on `page` comes back with.
fn answer_to(lists: Lists, page: &Url) -> String {
    match lists {
        Lists::OAuth => format!("code=synthetic&state={}", query(page, "state")),
        _ => "loginToken=synthetic-login-token".to_owned(),
    }
}

/// What a browser does with the redirect: one plain GET.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's browser, which connects to the login's loopback listener alone"
)]
async fn visit(address: &Url) -> String {
    let port = address.port().expect("a port");
    let mut socket = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("the login listens");
    let target = format!("{}?{}", address.path(), address.query().unwrap_or_default());
    socket
        .write_all(
            format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .expect("sent");
    let mut answer = String::new();
    socket.read_to_string(&mut answer).await.expect("answered");
    answer
}

/// Single sign-on is taken where the server lists it, without a word to the
/// user about OAuth: the page is the homeserver's own, leads back to the
/// loopback address, and the token the browser brings there logs in, once.
#[test]
fn single_sign_on_completes_on_the_loopback_address() {
    run(async {
        let server = Server::new(Lists::Sso).await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: false });
        let (page, step_) = add.page().await;
        assert_eq!(page.path(), "/_matrix/client/v3/login/sso/redirect");
        assert!(step_ == PageStep::Open, "a direct account's page may open");
        let mut back = Url::parse(&query(&page, "redirectUrl")).expect("the redirect");
        assert_eq!(back.host_str(), Some("127.0.0.1"));

        // Another program on this machine asks first: the login goes on, and
        // nobody can take its port meanwhile (B251).
        let mut junk = back.clone();
        junk.set_query(Some("x=1"));
        for _ in 0..3 {
            visit(&junk).await;
            tokio::net::TcpListener::bind(("127.0.0.1", back.port().expect("a port")))
                .await
                .expect_err("the login keeps its port");
        }

        back.set_query(Some("loginToken=synthetic-login-token"));
        let answer = visit(&back).await;
        assert!(answer.starts_with("HTTP/1.1 200"));
        assert!(!answer.to_lowercase().contains("kyubi"), "names no program");
        let started = add.end().await.expect("the account is added");
        assert_eq!(server.logins.load(Ordering::SeqCst), 1);
        let bodies = server.bodies("/_matrix/client/v3/login").await;
        let body: serde_json::Value =
            serde_json::from_slice(bodies.first().expect("a login")).expect("JSON");
        assert_eq!(
            body,
            json!({ "type": "m.login.token", "token": "synthetic-login-token" }),
            "no device name goes with it"
        );
        stop("the added actor stops", &started.handle).await;
    });
}

/// The final address pasted into the form completes the login too, as from
/// Tor Browser, which does not go to loopback addresses. Text that is no
/// answer is said to be none, and the login goes on.
#[test]
fn a_pasted_address_completes_a_login() {
    run(async {
        let server = Server::new(Lists::Sso).await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: false });
        let (page, _) = add.page().await;
        let back = query(&page, "redirectUrl");
        add.run.control.answer(page.to_string());
        let told = step("the text is refused", add.run.news.recv()).await;
        assert!(matches!(told, Some(AddNews::NotAnAnswer)));
        add.run
            .control
            .answer(format!("  {back}?loginToken=synthetic-login-token\n"));
        let started = add.end().await.expect("the account is added");
        stop("the added actor stops", &started.handle).await;
    });
}

/// A server that offers only OAuth is told nothing until the user agreed.
/// Then kyubi registers with the least the specification asks for, and its
/// page completes on the loopback address. The session is stored as OAuth's.
#[test]
fn oauth_waits_for_consent_and_registers_the_least() {
    run(async {
        let server = Server::new(Lists::OAuth).await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: false });
        let refused = add.end().await.expect_err("not agreed to");
        assert_eq!(refused.failure(), AddFailure::NeedsOAuth);
        assert_eq!(refused.left, Left::Nothing);
        assert_eq!(server.bodies("/oauth2/registration").await.len(), 0);
        add.assert_no_trace();

        let mut add = begin(&server, "", LoginBy::Browser { oauth: true });
        let (page, _) = add.page().await;
        let registered = server.bodies("/oauth2/registration").await;
        let registered: serde_json::Value =
            serde_json::from_slice(registered.first().expect("registered")).expect("JSON");
        let mut fields: Vec<&String> = registered.as_object().expect("an object").keys().collect();
        fields.sort();
        assert_eq!(
            fields,
            [
                "application_type",
                "client_uri",
                "grant_types",
                "redirect_uris",
                "response_types",
                "token_endpoint_auth_method"
            ],
            "no name, logo or contact"
        );
        assert_eq!(registered["client_uri"], CLIENT_URI);
        assert_eq!(
            registered["redirect_uris"],
            json!(["http://127.0.0.1/callback"])
        );

        let back = query(&page, "redirect_uri");
        // An answer with another state is another login's.
        let mut other = Url::parse(&back).expect("the redirect");
        other.set_query(Some("code=synthetic&state=other"));
        visit(&other).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(server.bodies("/oauth2/token").await.len(), 0);

        let mut answer = Url::parse(&back).expect("the redirect");
        answer
            .query_pairs_mut()
            .append_pair("code", "synthetic")
            .append_pair("state", &query(&page, "state"));
        visit(&answer).await;
        let started = add.end().await.expect("the account is added");
        assert_eq!(started.user_id.as_deref(), Some("@alice:server.name"));
        let state = AccountBook::open(add.store.as_ref(), &add.temp.data()).expect("book");
        assert_eq!(state.registry().expect("registry").accounts.len(), 1);
        stop("the added actor stops", &started.handle).await;
        assert_eq!(stored_kind(&add, started.acct), "oauth");
    });
}

fn stored_kind(add: &Added, acct: kyubi_matrix::storage::AcctId) -> &'static str {
    let key = kyubi_matrix::storage::StoreKey::read(add.store.as_ref(), acct)
        .expect("read")
        .expect("the store key");
    match kyubi_matrix::storage::session::load(add.store.as_ref(), &add.temp.data(), acct, &key)
        .expect("read")
        .expect("a session")
    {
        StoredSession::Matrix(_) => "matrix",
        StoredSession::OAuth(_) => "oauth",
    }
}

/// The user's "no" on the server's page ends the login.
#[test]
fn a_refusal_in_the_browser_ends_the_login() {
    run(async {
        let server = Server::new(Lists::OAuth).await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: true });
        let (page, _) = add.page().await;
        let state = query(&page, "state");
        add.run
            .control
            .answer(format!("error=access_denied&state={state}"));
        let refused = add.end().await.expect_err("refused");
        assert_eq!(refused.failure(), AddFailure::BrowserRefused);
        assert_eq!(refused.left, Left::Nothing);
        add.assert_no_trace();
    });
}

/// What the server refuses of the browser's answer is said of that answer,
/// and not of a password nobody typed; and nothing is left behind (B254).
#[test]
fn a_refused_answer_is_told_as_one() {
    run(async {
        let refusal = |code| ResponseTemplate::new(400).set_body_json(json!({ "error": code }));
        for lists in [Lists::Sso, Lists::OAuth] {
            let server = Server::new(lists).await;
            for (at, answer) in [
                (
                    "/_matrix/client/v3/login",
                    ResponseTemplate::new(403).set_body_json(json!({
                        "errcode": "M_FORBIDDEN",
                        "error": "synthetic"
                    })),
                ),
                ("/oauth2/token", refusal("invalid_grant")),
            ] {
                Mock::given(method("POST"))
                    .and(path(at))
                    .respond_with(answer)
                    .with_priority(1)
                    .mount(server.mock.server())
                    .await;
            }
            let mut add = begin(&server, "", LoginBy::Browser { oauth: true });
            let (page, _) = add.page().await;
            add.run.control.answer(answer_to(lists, &page));
            let refused = add.end().await.expect_err("refused");
            assert_eq!(refused.failure(), AddFailure::AnswerRefused);
            assert_eq!(refused.left, Left::Nothing);
            add.assert_no_trace();
        }
    });
}

/// An OAuth server that takes the answer and says nothing does not hold the
/// add for good: a stop cannot end it there (AA-1). Nobody knows then
/// whether a device was made (B252).
#[test]
fn an_oauth_server_that_never_answers_ends_the_add() {
    run(async {
        let server = Server::new(Lists::OAuth).await;
        Mock::given(method("POST"))
            .and(path("/oauth2/token"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(600)))
            .with_priority(1)
            .mount(server.mock.server())
            .await;
        let temp = Temp::new("adding");
        let store = Arc::new(MemoryStore::default());
        let homeserver = server.mock.uri();
        let run = manager(&temp, &store, std::slice::from_ref(&homeserver))
            .with_answer_limit(Duration::from_millis(300))
            .add(NewLogin {
                homeserver,
                user: String::new(),
                how: LoginBy::Browser { oauth: true },
                profile: DEFAULT_PROFILE.to_owned(),
                network: NetworkPolicy::Direct,
            });
        let mut add = Added { temp, store, run };
        let (page, _) = add.page().await;
        add.run.control.answer(answer_to(Lists::OAuth, &page));
        let ended = add.end().await.expect_err("no answer");
        assert_eq!(ended.failure(), AddFailure::NoAnswer);
        assert_eq!(ended.left, Left::Unknown);
        add.assert_no_trace();
    });
}

/// A server with no login through the browser says so.
#[test]
fn a_server_without_a_browser_login_is_told() {
    run(async {
        let server = Server::new(Lists::Password).await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: true });
        let refused = add.end().await.expect_err("nothing offered");
        assert_eq!(refused.failure(), AddFailure::NoBrowserLogin);
        add.assert_no_trace();
    });
}

/// AA-11: a server that does not say whether it has single sign-on is not
/// taken for one that has only OAuth, though the user agreed to that.
#[test]
fn a_lost_answer_about_single_sign_on_leads_to_no_registration() {
    run(async {
        let server = Server::new(Lists::OAuth).await;
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/login"))
            .respond_with(ResponseTemplate::new(403).set_body_string("no answer"))
            .with_priority(1)
            .mount(server.mock.server())
            .await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: true });
        let refused = add.end().await.expect_err("not known");
        assert_eq!(refused.failure(), AddFailure::Login);
        assert_eq!(server.bodies("/oauth2/registration").await.len(), 0);
        add.assert_no_trace();
    });
}

/// AA-1: a stop while the browser is waited for ends the add at once, and
/// so does the form's going away; nothing was logged in, and nothing stays.
#[test]
fn a_stop_ends_the_wait_for_the_browser() {
    run(async {
        let server = Server::new(Lists::Sso).await;
        let mut add = begin(&server, "", LoginBy::Browser { oauth: false });
        let _page = add.page().await;
        add.run.control.stop();
        let stopped = add.end().await.expect_err("stopped");
        assert_eq!(stopped.failure(), AddFailure::Stopped);
        assert_eq!(stopped.left, Left::Nothing);
        add.assert_no_trace();

        let mut add = begin(&server, "", LoginBy::Browser { oauth: false });
        let _page = add.page().await;
        let Added { temp, store, run } = add;
        let AddRun {
            mut outcome,
            news,
            control,
        } = run;
        drop((news, control));
        let ended = step("the add ends", &mut outcome).await.expect("answered");
        assert_eq!(
            ended.err().map(|e| e.failure()),
            Some(AddFailure::Stopped),
            "nobody can answer any more"
        );
        assert_eq!(server.logins.load(Ordering::SeqCst), 0);
        drop((temp, store));
    });
}

/// AA-2, AA-3: a stop while the login is on its way waits for the answer,
/// signs the new device out again and leaves nothing.
#[test]
fn a_stop_during_the_login_signs_the_device_out() {
    run(async {
        let server = Server::slow(Lists::Password, Duration::from_millis(700)).await;
        let mut add = begin(&server, "example", password());
        step("the login is sent", async {
            while server.logins.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        add.run.control.stop();
        let stopped = add.end().await.expect_err("stopped");
        assert_eq!(stopped.failure(), AddFailure::Stopped);
        assert_eq!(stopped.left, Left::Nothing);
        assert_eq!(server.logouts.load(Ordering::SeqCst), 1);
        assert_eq!(server.logins.load(Ordering::SeqCst), 1);
        add.assert_no_trace();
    });
}

/// NP-4, D322: "require Tor" turned on ends a login that waits for the
/// browser, and nothing is left of it.
#[test]
fn requiring_tor_ends_the_wait_for_the_browser() {
    run(async {
        let server = Server::new(Lists::Sso).await;
        let (manager, mut add) = begin_managed(&server, "", LoginBy::Browser { oauth: false });
        let _page = add.page().await;
        manager.require_tor(DEFAULT_PROFILE);
        let refused = add.end().await.expect_err("refused");
        assert_eq!(refused.failure(), AddFailure::TorRequired);
        assert_eq!(refused.left, Left::Nothing);
        assert_eq!(server.logins.load(Ordering::SeqCst), 0);
        add.assert_no_trace();
    });
}

/// NP-4, D322, AA-2: turned on once the account may have published its
/// identity, "require Tor" drops what is being sent and keeps the account,
/// which does not start: no sync follows, and no sign-out.
#[test]
fn requiring_tor_keeps_an_account_that_published_and_does_not_start_it() {
    run(async {
        let server = Server::new(Lists::Password).await;
        Mock::given(method("POST"))
            .and(path_regex("/keys/query$"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(60)))
            .with_priority(1)
            .mount(server.mock.server())
            .await;
        let (manager, mut add) = begin_managed(&server, "example", password());
        let kept = step("the account is kept", add.run.news.recv()).await;
        assert!(matches!(kept, Some(AddNews::Kept)));
        let asked = tokio::time::Instant::now();
        manager.require_tor(DEFAULT_PROFILE);
        let mut started = add.end().await.expect("the account stays");
        // Half of what the server takes over its answer.
        assert!(asked.elapsed() < Duration::from_secs(30));
        step("the start is refused", async {
            loop {
                match started.events.recv().await {
                    Some(AccountEvent::TorRequired) => return,
                    Some(_) => {}
                    None => unreachable!("the account ended without a reason"),
                }
            }
        })
        .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        let requests = server.mock.server().received_requests().await;
        let syncs = requests
            .unwrap_or_default()
            .iter()
            .filter(|r| r.url.path().ends_with("/sync"))
            .count();
        assert_eq!((syncs, server.logouts.load(Ordering::SeqCst)), (0, 0));
        let book = AccountBook::open(add.store.as_ref(), &add.temp.data()).expect("book");
        assert_eq!(book.registry().expect("registry").accounts.len(), 1);
    });
}

/// D233: what the SDK does by itself after a login ends with it too. It
/// goes on by the answers that come, so none may be asked for once the add
/// has ended.
#[test]
fn requiring_tor_ends_what_the_sdk_began_after_the_login() {
    run(async {
        let server = Server::new(Lists::Password).await;
        Mock::given(method("POST"))
            .and(path_regex("/keys/query$"))
            .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(1)))
            .with_priority(1)
            .mount(server.mock.server())
            .await;
        let (manager, mut add) = begin_managed(&server, "example", password());
        let kept = step("the account is kept", add.run.news.recv()).await;
        assert!(matches!(kept, Some(AddNews::Kept)));
        manager.require_tor(DEFAULT_PROFILE);
        let _started = add.end().await.expect("the account stays");
        let asked = async || {
            let requests = server.mock.server().received_requests().await;
            requests.unwrap_or_default().len()
        };
        // What was on its way when the add ended still arrives.
        tokio::time::sleep(Duration::from_millis(500)).await;
        let before = asked().await;
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(asked().await, before);
    });
}

/// A login whose answer never came is told as one that may have left a
/// device, and is not sent again by itself.
#[test]
fn a_login_without_a_readable_answer_is_sent_once() {
    run(async {
        let server = Server::new(Lists::Password).await;
        let logins = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&logins);
        Mock::given(method("POST"))
            .and(path("/_matrix/client/v3/login"))
            .respond_with(move |_: &Request| {
                counted.fetch_add(1, Ordering::SeqCst);
                ResponseTemplate::new(502)
            })
            .with_priority(1)
            .mount(server.mock.server())
            .await;
        let mut add = begin(&server, "example", password());
        let failed = add.end().await.expect_err("no answer");
        assert_eq!(failed.left, Left::Unknown);
        assert_eq!(logins.load(Ordering::SeqCst), 1);
        add.assert_no_trace();
    });
}

/// A proxy's address that is none is told as such, before anything is
/// sent; and a `tor` login without a helper is refused, not sent another
/// way (D6).
#[test]
fn a_bad_proxy_and_a_missing_helper_send_nothing() {
    run(async {
        for (network, wanted) in [
            (
                NetworkPolicy::Proxy {
                    url: "ftp://127.0.0.1:8080".to_owned(),
                },
                AddFailure::ProxyAddress,
            ),
            (
                NetworkPolicy::Proxy {
                    url: "no address".to_owned(),
                },
                AddFailure::ProxyAddress,
            ),
            (
                NetworkPolicy::TorExternal {
                    external_socks: "socks5h://127.0.0.1".to_owned(),
                },
                AddFailure::ProxyAddress,
            ),
            // Nothing listens there: whichever of the two is at fault, the
            // form must not blame the homeserver alone (B254).
            (
                NetworkPolicy::Proxy {
                    url: "http://127.0.0.1:9".to_owned(),
                },
                AddFailure::NotThrough,
            ),
            (NetworkPolicy::Tor, AddFailure::TorDown),
        ] {
            let server = Server::new(Lists::Password).await;
            let temp = Temp::new("adding");
            let store = Arc::new(MemoryStore::default());
            let homeserver = server.mock.uri();
            let run = manager(&temp, &store, std::slice::from_ref(&homeserver)).add(NewLogin {
                homeserver,
                user: "example".to_owned(),
                how: password(),
                profile: DEFAULT_PROFILE.to_owned(),
                network,
            });
            let mut add = Added { temp, store, run };
            let failed = add.end().await.expect_err("refused");
            assert_eq!(failed.failure(), wanted);
            assert_eq!(failed.left, Left::Nothing);
            add.assert_no_trace();
            let requests = server.mock.server().received_requests().await;
            assert!(requests.unwrap_or_default().is_empty(), "nothing was sent");
        }
    });
}

/// A login and the account after it go through the user's proxy: the only
/// address asked is the proxy's.
#[test]
fn a_proxy_account_logs_in_and_syncs_through_its_proxy() {
    run(async {
        // An `http` proxy is asked for the whole URL of an `http` request,
        // so a mock server is one that answers for every host.
        let server = Server::new(Lists::Password).await;
        let homeserver = "http://homeserver.invalid".to_owned();
        let temp = Temp::new("adding");
        let store = Arc::new(MemoryStore::default());
        let run = manager(&temp, &store, std::slice::from_ref(&homeserver)).add(NewLogin {
            homeserver: homeserver.clone(),
            user: "example".to_owned(),
            how: password(),
            profile: DEFAULT_PROFILE.to_owned(),
            network: NetworkPolicy::Proxy {
                url: server.mock.uri(),
            },
        });
        let mut add = Added { temp, store, run };
        let started = add.end().await.expect("the account is added");
        assert_eq!(server.logins.load(Ordering::SeqCst), 1);
        step("the account syncs through the proxy", async {
            loop {
                let requests = server.mock.server().received_requests().await;
                if requests
                    .unwrap_or_default()
                    .iter()
                    .any(|r| r.url.path().ends_with("/sync"))
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        stop("the added actor stops", &started.handle).await;
    });
}
