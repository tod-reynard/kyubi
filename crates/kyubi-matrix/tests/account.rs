// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the account path through kyubi's own constructors
//! (testing-and-automation.md, Mock homeserver through kyubi's own
//! constructor): `build_client` against matrix-sdk's `MatrixMockServer`,
//! admitted by the harness allowlist (Q74), never through
//! `MockClientBuilder`.

use std::time::Duration;

use kyubi_core::egress::Stage;
use kyubi_core::network::{Environment, UrlParts};
use kyubi_matrix::account::{
    AccountDirs, BuildError, ClientSpec, LoginError, build_client, login_password, url_parts,
};
use kyubi_matrix::storage::{AcctId, FileStore, NetworkPolicy, StoreKey};
use matrix_sdk::authentication::matrix::MatrixSession;
use matrix_sdk::config::RequestConfig;
use matrix_sdk::ruma::api::client::account::whoami;
use matrix_sdk::ruma::{device_id, owned_device_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{SessionMeta, SessionTokens};

/// A temporary directory for one test, removed on drop.
struct Temp(std::path::PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let mut raw = [0u8; 8];
        getrandom::fill(&mut raw).expect("randomness");
        let suffix = format!("{:016x}", u64::from_le_bytes(raw));
        let dir = std::env::temp_dir().join(format!("kyubi-t0-{name}-{suffix}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _removed = std::fs::remove_dir_all(&self.0);
    }
}

/// Everything `build_client` borrows, owned by the test.
struct Account {
    _temp: Temp,
    dirs: AccountDirs,
    key: StoreKey,
    homeserver: String,
    harness: Vec<UrlParts>,
}

impl Account {
    fn new(name: &str, homeserver: &str, harness: &[&str]) -> Self {
        let temp = Temp::new(name);
        let acct = AcctId::new_random();
        let store = FileStore::new(&temp.0.join("secrets")).expect("fixture store");
        let key = StoreKey::create(&store, acct).expect("store key");
        Self {
            dirs: AccountDirs::new(&temp.0.join("data"), &temp.0.join("cache"), acct),
            _temp: temp,
            key,
            homeserver: homeserver.to_owned(),
            harness: harness
                .iter()
                .map(|url| url_parts(url, "harness").expect("harness URL"))
                .collect(),
        }
    }

    fn spec(&self) -> ClientSpec<'_> {
        ClientSpec {
            homeserver: &self.homeserver,
            network: &NetworkPolicy::Direct,
            stage: Stage::Account,
            env: Environment::Plain,
            harness: &self.harness,
            dirs: &self.dirs,
            store_key: &self.key,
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
        }
    }
}

async fn server() -> MatrixMockServer {
    let server = MatrixMockServer::new().await;
    server
        .mock_versions()
        .with_simplified_sliding_sync()
        .ok()
        .mount()
        .await;
    server
}

/// Q74: with the mock server on the harness allowlist, kyubi's own
/// constructor builds a client for its plain-HTTP loopback URL.
#[tokio::test]
async fn build_client_admits_a_harness_homeserver() {
    let server = server().await;
    let account = Account::new("admit", &server.uri(), &[&server.uri()]);
    let client = build_client(&account.spec())
        .await
        .expect("a listed harness homeserver is admitted");
    // Media comes from the authenticated endpoints alone (Q73).
    let fetcher = client.get_media_fetcher().await;
    assert!(format!("{fetcher:?}").starts_with("AuthenticatedMedia"));
}

/// `security.encryption.receive_from` (accounts-and-crypto.md, MSC4153): the value a
/// `ClientSpec` carries is the trust requirement of the built client's
/// decryption settings, `cross-signed` as `CrossSigned` and so on.
#[tokio::test]
async fn build_client_takes_the_specs_receive_from() {
    use kyubi_matrix::account::ReceiveFrom;
    use matrix_sdk_base::crypto::TrustRequirement;

    let server = server().await;
    for (name, receive_from) in [
        ("cross-signed", ReceiveFrom::CrossSigned),
        ("or-legacy", ReceiveFrom::CrossSignedOrLegacy),
        ("any-device", ReceiveFrom::AnyDevice),
    ] {
        let account = Account::new(name, &server.uri(), &[&server.uri()]);
        let spec = ClientSpec {
            receive_from,
            ..account.spec()
        };
        let client = build_client(&spec).await.expect("the client is built");
        let built = client.decryption_settings().sender_device_trust_requirement;
        // `TrustRequirement` has no `PartialEq` in matrix-sdk-crypto 0.20.0.
        assert!(
            matches!(
                (receive_from, built),
                (ReceiveFrom::CrossSigned, TrustRequirement::CrossSigned)
                    | (
                        ReceiveFrom::CrossSignedOrLegacy,
                        TrustRequirement::CrossSignedOrLegacy
                    )
                    | (ReceiveFrom::AnyDevice, TrustRequirement::Untrusted)
            ),
            "{name} built as {built:?}"
        );
    }
}

/// `security.encryption.send_to` (accounts-and-crypto.md, MSC4153; D135): each value
/// maps to its SDK recipient strategy, `cross-signed-devices`, the default,
/// to `IdentityBasedStrategy`. The built client keeps the strategy in its
/// base client, which matrix-sdk 0.20.0 does not expose, so the mapping
/// `build_client` passes is what is checked.
#[test]
fn send_to_maps_to_its_recipient_strategy() {
    use kyubi_matrix::account::SendTo;
    use matrix_sdk_base::crypto::CollectStrategy;

    assert_eq!(SendTo::default(), SendTo::CrossSignedDevices);
    for (send_to, strategy) in [
        (SendTo::VerifiedDevices, CollectStrategy::OnlyTrustedDevices),
        (
            SendTo::CrossSignedDevices,
            CollectStrategy::IdentityBasedStrategy,
        ),
        (SendTo::AllDevices, CollectStrategy::AllDevices),
    ] {
        assert_eq!(send_to.strategy(), strategy, "{send_to:?}");
    }
}

/// Q74: without the allowlist the same URL is refused by NP-1, before any
/// request leaves, and with a list that does not name it, by not-on-harness.
#[tokio::test]
async fn build_client_refuses_plain_http_outside_the_harness() {
    let server = server().await;
    let account = Account::new("refuse", &server.uri(), &[]);
    let refused = build_client(&account.spec()).await;
    assert!(
        matches!(&refused, Err(BuildError::Refused(r)) if r.homeserver_scheme),
        "plain http is refused with no harness list"
    );
    let other = Account::new("other", &server.uri(), &["http://127.0.0.1:1"]);
    let refused = build_client(&other.spec()).await;
    assert!(
        matches!(&refused, Err(BuildError::Refused(r)) if r.not_on_harness),
        "a homeserver off the harness list is refused"
    );
    let requests = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    assert!(requests.is_empty(), "nothing reached the server");
}

/// NP-8: a `tor-external` SOCKS URL that names no port is refused by the
/// core, before any request leaves, not guessed at in the shell.
#[tokio::test]
async fn build_client_refuses_a_tor_external_url_without_a_port() {
    let server = server().await;
    let account = Account::new("noport", &server.uri(), &[&server.uri()]);
    let network = NetworkPolicy::TorExternal {
        external_socks: "socks5h://127.0.0.1".to_owned(),
    };
    let spec = ClientSpec {
        network: &network,
        ..account.spec()
    };
    let refused = build_client(&spec).await;
    assert!(
        matches!(&refused, Err(BuildError::Refused(r)) if r.proxy_port),
        "a portless tor-external URL is refused by NP-8"
    );
    let requests = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    assert!(requests.is_empty(), "nothing reached the server");
}

/// NP-4: with `network.tor.required` on, a `direct` and a `proxy` account are
/// refused before any request leaves, at onboarding as later. A `tor` and a
/// `tor-external` account are admitted, as far as asking for the lease and
/// the SOCKS slots this test gives them none of.
#[tokio::test]
async fn np4_build_client_reads_require_tor_from_its_setting() {
    let server = server().await;
    let account = Account::new("np4", &server.uri(), &[&server.uri()]);
    let proxy = NetworkPolicy::Proxy {
        url: server.uri().clone(),
    };
    for network in [&NetworkPolicy::Direct, &proxy] {
        for stage in [Stage::Onboarding, Stage::Account] {
            let spec = ClientSpec {
                network,
                stage,
                require_tor: true,
                ..account.spec()
            };
            let refused = build_client(&spec).await;
            assert!(
                matches!(&refused, Err(BuildError::Refused(r)) if r.require_tor),
                "an account that does not use Tor is refused"
            );
        }
    }
    let external = NetworkPolicy::TorExternal {
        external_socks: "socks5h://127.0.0.1:1".to_owned(),
    };
    for network in [&NetworkPolicy::Tor, &external] {
        let spec = ClientSpec {
            network,
            require_tor: true,
            ..account.spec()
        };
        let admitted = build_client(&spec).await;
        assert!(
            admitted.is_err() && !matches!(&admitted, Err(BuildError::Refused(_))),
            "an account that uses Tor passes the policy and waits for its route"
        );
    }
    let requests = server
        .server()
        .received_requests()
        .await
        .unwrap_or_default();
    assert!(requests.is_empty(), "nothing reached the server");
}

/// NP-9: on a system with a Tails marker a `tor` account is refused as Tor
/// over Tor while `network.tor.detect_environment` is on, and admitted once
/// it is off. Admitted, it gets as far as asking for its lease from the
/// `kyubi-tor` supervisor, which this test gives it none of, so nothing
/// opens a connection either way.
#[tokio::test]
async fn np9_build_client_reads_detection_from_its_setting() {
    let account = Account::new("np9", "https://example.org", &[]);
    let on = ClientSpec {
        network: &NetworkPolicy::Tor,
        env: Environment::Tails,
        detect_environment: true,
        ..account.spec()
    };
    let refused = build_client(&on).await;
    assert!(
        matches!(&refused, Err(BuildError::Refused(r)) if r.tor_over_tor),
        "with detection on, Tails refuses a tor account as Tor over Tor"
    );
    let off = ClientSpec {
        detect_environment: false,
        ..on
    };
    let admitted = build_client(&off).await;
    assert!(
        matches!(&admitted, Err(BuildError::Tor(None))),
        "with detection off the account is admitted and waits for its lease"
    );
}

/// D13: a server without simplified sliding sync is the `Unsupported`
/// state.
#[tokio::test]
async fn a_server_without_simplified_sliding_sync_is_unsupported() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().ok().mount().await;
    let account = Account::new("unsupported", &server.uri(), &[&server.uri()]);
    let result = build_client(&account.spec()).await;
    assert!(matches!(result, Err(BuildError::Unsupported)));
}

/// Q41: a request's `RequestConfig::timeout` applies to kyubi's own HTTP
/// client, which sets no client-wide timeout.
#[tokio::test]
async fn request_timeout_applies_to_kyubis_http_client() {
    use matrix_sdk::test_utils::wiremock::matchers::{method, path};
    use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};

    let server = server().await;
    Mock::given(method("GET"))
        .and(path("/_matrix/client/v3/account/whoami"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "user_id": "@q41:hs.test" }))
                .set_delay(Duration::from_secs(3)),
        )
        .mount(server.server())
        .await;
    let account = Account::new("q41", &server.uri(), &[&server.uri()]);
    let client = build_client(&account.spec()).await.expect("build");
    client
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: user_id!("@q41:hs.test").to_owned(),
                device_id: owned_device_id!("Q41DEVICE"),
            },
            tokens: SessionTokens {
                access_token: "q41-token".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .expect("restore");
    let started = std::time::Instant::now();
    let short = client
        .send(whoami::v3::Request::new())
        .with_request_config(
            RequestConfig::new()
                .timeout(Duration::from_millis(300))
                .disable_retry(),
        )
        .await;
    assert!(short.is_err(), "a 300 ms timeout ends a 3 s response");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "and it ends early"
    );
    let long = client
        .send(whoami::v3::Request::new())
        .with_request_config(
            RequestConfig::new()
                .timeout(Duration::from_secs(10))
                .disable_retry(),
        )
        .await;
    assert!(long.is_ok(), "a 10 s timeout lets the 3 s response through");
}

/// Q99: a client built through kyubi's constructor takes part in the
/// encryption mocks when it restores the token that
/// `client_builder_for_crypto_end_to_end` registered for its user.
#[tokio::test]
async fn kyubis_client_takes_part_in_the_encryption_mocks() {
    let server = server().await;
    server.mock_crypto_endpoints_preset().await;
    let alice_id = user_id!("@alice:hs.test");
    let bob_id = user_id!("@bob:hs.test");
    // The first registration is TOKEN_0: the counter starts at zero
    // (encryption.rs, client_builder_for_crypto_end_to_end).
    let _registered = server.client_builder_for_crypto_end_to_end(alice_id, device_id!("ALICEDEV"));
    let bob = server
        .client_builder_for_crypto_end_to_end(bob_id, device_id!("BOBDEV"))
        .build()
        .await;
    let account = Account::new("q99", &server.uri(), &[&server.uri()]);
    let alice = build_client(&account.spec()).await.expect("build");
    alice
        .restore_session(MatrixSession {
            meta: SessionMeta {
                user_id: alice_id.to_owned(),
                device_id: owned_device_id!("ALICEDEV"),
            },
            tokens: SessionTokens {
                access_token: "TOKEN_0".to_owned(),
                refresh_token: None,
            },
        })
        .await
        .expect("restore");
    server.exchange_e2ee_identities(&alice, &bob).await;
    let device = alice
        .encryption()
        .get_device(bob_id, device_id!("BOBDEV"))
        .await
        .expect("the crypto store answers");
    assert!(
        device.is_some(),
        "kyubi's client learned bob's device through the mocks"
    );
}

/// What reached a mock server: each request's path.
async fn paths(server: &MatrixMockServer) -> Vec<String> {
    server
        .server()
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| r.url.path().to_owned())
        .collect()
}

/// `.well-known` discovery (accounts-and-crypto.md, Adding an account,
/// step 1): on the onboarding stage the typed server name resolves to the
/// homeserver its `.well-known/matrix/client` names, which the core admits
/// before the client's first request to it; the server name's own host is
/// asked for nothing else.
#[tokio::test]
async fn onboarding_resolves_the_server_name_through_well_known() {
    let homeserver = server().await;
    let name = MatrixMockServer::new().await;
    name.mock_well_known()
        .ok_with_homeserver_url(&homeserver.uri())
        .mount()
        .await;
    let account = Account::new("discover", &name.uri(), &[&name.uri(), &homeserver.uri()]);
    let spec = ClientSpec {
        stage: Stage::Onboarding,
        ..account.spec()
    };
    let client = build_client(&spec)
        .await
        .expect("the discovered homeserver is admitted");
    assert_eq!(
        client.homeserver().as_str().trim_end_matches('/'),
        homeserver.uri(),
        "the client talks to the homeserver discovery named"
    );
    assert_eq!(
        paths(&name).await,
        ["/.well-known/matrix/client"],
        "the server name's host was asked for discovery alone"
    );
    assert!(
        paths(&homeserver)
            .await
            .iter()
            .any(|p| p == "/_matrix/client/versions"),
        "the versions come from the discovered homeserver"
    );
    assert_eq!(
        kyubi_matrix::account::resolved_homeserver(&account.homeserver, &client),
        client.homeserver().to_string(),
        "the registry records the resolved homeserver"
    );
}

/// A server name typed without a scheme is first contacted over `https`,
/// as matrix-sdk does, and the core judges that URL: here the harness
/// lists only the plain-HTTP mock, so the `https` host is refused before
/// any request leaves.
#[tokio::test]
async fn onboarding_judges_the_host_a_bare_server_name_first_contacts() {
    let server = server().await;
    let bare = server.uri().trim_start_matches("http://").to_owned();
    let parts = kyubi_matrix::account::first_contact(&bare).expect("a server name");
    assert_eq!(
        parts.scheme, "https",
        "a bare name is first contacted over https"
    );
    let account = Account::new("bare", &bare, &[&server.uri()]);
    let spec = ClientSpec {
        stage: Stage::Onboarding,
        ..account.spec()
    };
    let refused = build_client(&spec).await;
    assert!(
        matches!(&refused, Err(BuildError::Refused(r)) if r.not_on_harness),
        "the https host off the harness list is refused"
    );
    assert!(
        paths(&server).await.is_empty(),
        "nothing reached the server"
    );
}

/// A `.well-known` answer naming a host the core refuses (here one off the
/// harness list) fails the build before anything is sent to that host.
#[tokio::test]
async fn onboarding_refuses_a_discovered_homeserver_the_core_refuses() {
    let homeserver = server().await;
    let name = MatrixMockServer::new().await;
    name.mock_well_known()
        .ok_with_homeserver_url(&homeserver.uri())
        .mount()
        .await;
    let account = Account::new("delegated", &name.uri(), &[&name.uri()]);
    let spec = ClientSpec {
        stage: Stage::Onboarding,
        ..account.spec()
    };
    let refused = build_client(&spec).await;
    assert!(
        matches!(&refused, Err(BuildError::Refused(r)) if r.not_on_harness),
        "a discovered homeserver off the harness list is refused"
    );
    assert!(
        paths(&homeserver).await.is_empty(),
        "nothing reached the refused homeserver"
    );
}

/// D33, LR-8: the log redactor replaces only the names it knows, and a
/// request's own log records hold its URL, so a login tells each host
/// before the first request to it reaches a server: the host typed, then
/// the homeserver its `.well-known` names. The server part of a user ID
/// typed whole is told too, without its port, which no known name may hold.
#[tokio::test]
async fn a_login_tells_each_host_before_its_first_request() {
    use std::sync::{Arc, Mutex};

    use matrix_sdk::test_utils::wiremock::matchers::{method, path};
    use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};

    let told: Arc<Mutex<Vec<String>>> = Arc::default();
    // Each request's path, with whether its host was told when it arrived.
    let seen: Arc<Mutex<Vec<(String, bool)>>> = Arc::default();
    let answer = |host: &'static str, template: ResponseTemplate| {
        let (told, seen) = (Arc::clone(&told), Arc::clone(&seen));
        move |request: &Request| {
            let known = told.lock().expect("told").iter().any(|t| t == host);
            seen.lock()
                .expect("seen")
                .push((request.url.path().to_owned(), known));
            template.clone()
        }
    };
    let homeserver = MatrixMockServer::new().await;
    let name = MatrixMockServer::new().await;
    // The same loopback server under another name, so the two hosts differ.
    let typed = name.uri().replace("127.0.0.1", "localhost");
    Mock::given(method("GET"))
        .and(path("/.well-known/matrix/client"))
        .respond_with(answer(
            "localhost",
            ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "m.homeserver": { "base_url": homeserver.uri() }
            })),
        ))
        .mount(name.server())
        .await;
    Mock::given(method("GET"))
        .and(path("/_matrix/client/versions"))
        .respond_with(answer(
            "127.0.0.1",
            ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "versions": ["v1.11"],
                "unstable_features": { "org.matrix.simplified_msc3575": true }
            })),
        ))
        .mount(homeserver.server())
        .await;
    Mock::given(method("POST"))
        .and(path("/_matrix/client/v3/login"))
        .respond_with(answer(
            "127.0.0.1",
            ResponseTemplate::new(403).set_body_json(serde_json::json!({
                "errcode": "M_FORBIDDEN",
                "error": "synthetic"
            })),
        ))
        .mount(homeserver.server())
        .await;

    let account = Account::new("tell", &typed, &[&typed, &homeserver.uri()]);
    let hook = Arc::clone(&told);
    let refused = login_password(
        &account.spec(),
        "@alice:typed.example.org:8448",
        "synthetic",
        &move |host: &str| hook.lock().expect("told").push(host.to_owned()),
    )
    .await;
    assert!(
        matches!(refused, Err(LoginError::Rejected(_))),
        "the mock refuses the login"
    );
    let seen = seen.lock().expect("seen").clone();
    for wanted in [
        "/.well-known/matrix/client",
        "/_matrix/client/versions",
        "/_matrix/client/v3/login",
    ] {
        assert!(
            seen.iter().any(|(path, _)| path == wanted),
            "{wanted} was asked for: {seen:?}"
        );
    }
    assert!(
        seen.iter().all(|(_, known)| *known),
        "every request's host was told before it: {seen:?}"
    );
    assert_eq!(
        *told.lock().expect("told"),
        ["typed.example.org", "localhost", "127.0.0.1"],
        "each host once, without a port"
    );
}

/// Without a `.well-known` answer the typed URL is the homeserver, and the
/// registry keeps it as it was typed.
#[tokio::test]
async fn onboarding_without_well_known_keeps_the_typed_url() {
    let server = server().await;
    let account = Account::new("typed", &server.uri(), &[&server.uri()]);
    let spec = ClientSpec {
        stage: Stage::Onboarding,
        ..account.spec()
    };
    let client = build_client(&spec)
        .await
        .expect("the typed URL is admitted");
    assert_eq!(
        kyubi_matrix::account::resolved_homeserver(&account.homeserver, &client),
        account.homeserver,
        "an unresolved URL is recorded as typed"
    );
}
