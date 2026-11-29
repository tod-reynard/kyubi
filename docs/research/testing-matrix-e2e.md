# Research: agent-driven testing, matrix-e2e (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Bottom line

I checked each claim on 2026-11-28 against primary sources: crates.io,
GitHub raw source at the release tags, Forgejo, GitLab, and official
docs. Each one is labelled **[V]** (verified in source or docs), **[S]**
(search snippet only) or **[I]** (inferred). Nothing was installed or
run.

The harness has four tiers behind one command, `cargo xtask e2e`.

| Tier | What runs | Windows dev | Windows CI | Linux CI |
|---|---|---|---|---|
| T0 mock | `MatrixMockServer` (wiremock) plus GPUI `TestAppContext`, all in-process | yes, needs nothing installed | yes | yes |
| T1 real server | Synapse in Docker (default), or tuwunel or continuwuity, seeded by a Rust seeding binary; scripted matrix-sdk peers | Docker Desktop on WSL2 | **no** (Windows runners cannot run Linux containers [S]) | yes |
| T2 OAuth | Synapse + MAS + Postgres | Docker | no | nightly |
| T3 leak/Tor | fake SOCKS5 recorder plus OS-level egress capture | opt-in, needs admin | yes (admin) | yes (sudo netns) |

With no flags, the command runs T0, then probes `docker info`. If Docker
is there it runs T1 against Synapse. If not, it writes
`SKIPPED tier=real reason=docker-unavailable` to
`target/e2e/summary.json` and the console. The skip is explicit, so an
agent cannot mistake it for a pass. T2 and T3 need explicit flags
(`--tier oauth`, `--tier leak`) because they need Postgres or admin
rights.

---

## 1. Throwaway homeservers

### Synapse (the default T1 backend)

- **Current release:** v1.166.0 (2026-11-24) on GitHub, PyPI and Docker
  Hub, as `matrixdotorg/synapse:v1.166.0` for amd64 and arm64 [V].
- **Windows:** running Synapse natively on Windows is "not officially
  supported"; the docs point to WSL [V]. Use Docker Desktop locally and
  Docker only on Linux CI.
- **Sliding sync (MSC4186):**
  - `experimental.msc3575_enabled` defaults to `True` in v1.166
    (`synapse/config/experimental.py`) [V].
  - The Rust `/versions` handler advertises
    `org.matrix.simplified_msc3575` [V].
  - The endpoint is
    `POST /_matrix/client/unstable/org.matrix.simplified_msc3575/sync`
    [V].
  - Nothing to configure.
- **Test config:** copy matrix-rust-sdk's own recipe
  (`testing/matrix-sdk-integration-testing/assets/ci-start.sh` at tag
  `matrix-sdk-0.20.0`) [V]:
  - run `/start.py generate`;
  - append `enable_registration: true`,
    `enable_registration_without_verification: true`, and every `rc_*`
    limiter (`rc_message`, `rc_registration`,
    `rc_login.{address,account,failed_attempts}`, `rc_joins`,
    `rc_invites`, `rc_3pid_validation`, `rc_admin_redaction`) at 1000/s
    with burst 1000;
  - then `/start.py run`.
  - Also consider `rc_room_creation`, `rc_delayed_event_mgmt`,
    `rc_media_create`, `rc_profile` and `rc_presence`, which exist in
    the v1.166 docs [V].
  - Registration uses the `m.login.dummy` UIAA stage, as in `helpers.rs`
    [V].
- **Version pinning:**
  - Upstream integration CI uses
    `ghcr.io/matrix-org/synapse-service:v1.117.0` (the Complement
    image), while the local Dockerfile pins `synapse:v1.151.0` [V].
  - Synapse v1.166 paired with SDK 0.20 has not been tested upstream
    [I].
  - Run both v1.151.0 and v1.166.0 in the CI matrix.

### continuwuity

- **Current release:** stable v26.9.4; v26.11.0-rc.1 came out 2026-11-27
  [V].
- **Where to get it:** development happens on Forgejo; GitHub is a
  mirror [V]. Binaries are Linux-only (amd64 and arm64, static and
  glibc) [V]. The image is
  `forgejo.ellis.link/continuwuation/continuwuity:latest` [V].
- **MSC4186:** `src/core/matrix/versions.rs` at v26.9.4 advertises
  `("org.matrix.simplified_msc3575", true)` [V].
- **OAuth:**
  - A `[global.oauth]` section with
    `compatibility_mode = "disabled" | "hybrid" | "exclusive"`; the
    commented default is `hybrid` [V].
  - `src/api/client/oauth/` contains `register_client.rs`,
    `server_metadata.rs` and `token.rs`, so there is a native OAuth
    server [V].
  - `[global.oauth.oidc]` delegates to an upstream OIDC identity
    provider [V].
  - I found nothing about MAS delegation [I].
- **Registration gotcha:**
  `yes_i_am_very_very_sure_i_want_an_open_registration_server_prone_to_abuse`
  "only works if continuwuity was compiled from source with the
  'openreg' compile-time feature" [V]. With the prebuilt image, seed
  users through `registration_token`. The other keys exist as named:
  `allow_registration`, `allow_federation`, `server_name`,
  `database_path`, `address`, `port` [V].

### tuwunel

- **Current release:** v2.1.0 (2026-11-26) [V]. Release assets are
  Linux-only (deb, rpm, zst, OCI) [V]. Images are
  `ghcr.io/matrix-construct/tuwunel:latest` and
  `docker.io/jevolk/tuwunel` [V].
- **MSC4186:** `src/api/client/versions.rs` lists
  `org.matrix.simplified_msc3575`, plus `org.matrix.msc4262` (profiles
  extension) and `org.matrix.msc4538` (to-device extension) [V]. The
  `sync/v5` handlers exist [V].
- **OAuth:** a built-in OAuth 2.0/OIDC authorization server [V]:
  - covers MSC3861, MSC2964/2965/2966/2967, MSC4191, MSC4312 and MSC4341
    (device grant);
  - enabled by `[global.well_known] client = ...` plus
    `oidc_native_auth = true`;
  - can use MAS as an upstream provider.
- **Config in 2.x:**
  - Registration moved to `[global.registration]` with `enable`,
    `token`/`token_file`, and the open-registration key [V].
  - Env overrides use `TUWUNEL_` plus the key path with `__` between
    levels [V]. I have not checked exact env names for nested keys, so
    use a TOML file.
  - Misspelled keys are ignored unless
    `configuration.error_on_unknown_opts = true` [V].
  - It also runs Complement and Complement-Crypto against
    matrix-rust-sdk: 21 of 26 crypto test groups pass, with 5 skipped
    [V].

**Sliding sync discovery, all three servers:** matrix-sdk 0.20
`VersionBuilder` has `Discover`, `DiscoverStable` and `DiscoverUnstable`
and knows a `org.matrix.simplified_msc3575.stable` flag [V].
**None of the three servers advertises `.stable`** [V]. Kyubi should use
`Discover` or `DiscoverUnstable`; `DiscoverStable` would fail everywhere
today. Add a T0 test that mocks `/versions` with and without the flag.

### Matrix Authentication Service (T2)

- **Current release:** v1.30.0 (2026-11-24) [V]. The CLI ships only as
  Linux x86_64 and aarch64 binaries; the image is
  `ghcr.io/element-hq/matrix-authentication-service` [V]. It requires
  PostgreSQL (13 or later recommended) [V] and supports Synapse ≥1.136.0
  only [V].
- **Wiring:** MAS
  `matrix: {kind: synapse, homeserver, endpoint, secret}`, plus Synapse
  `matrix_authentication_service: {enabled: true, endpoint, secret}`.
  The old `experimental_features.msc3861` block now makes Synapse refuse
  to start [V].
- **Legacy login:** `/login`, `/logout` and `/refresh` must be
  reverse-proxied to MAS for the compatibility layer [V].
- **Seeding:**
  `mas-cli manage register-user --yes <u> --password <p> --ignore-password-complexity`
  [V]. For scripted peers,
  `mas-cli manage issue-compatibility-token <user> <device>` mints a
  token without a browser [V]. I have not checked whether Synapse's
  shared-secret admin registration still works with MAS enabled; don't
  rely on it.
- **Driving the OAuth login flow:**
  - Test kyubi's OAuth logic in T0 with `MatrixMockServer::oauth()`. It
    mocks server metadata, dynamic registration, device authorization,
    token and revocation, and
    `MockClientBuilder::logged_in_with_oauth()` restores a mock OAuth
    session [V].
  - The real MAS login form still needs either a headless browser
    driving only the MAS page, or an HTTP client posting the form [I].
    Keep that to one nightly test.

### Complement

Complement is a black-box test suite for *homeservers*, needing Go and
Docker, so it is not relevant to testing kyubi [V]. Two parts are worth
borrowing:

- Its `synapse-service` image starts quickly (matrix-rust-sdk CI uses
  it).
- Complement-Crypto is a *client* E2EE suite. It drives matrix-rust-sdk
  through FFI and Go bindings, which is too heavy to adopt, but its
  scenario list (backup, key rotation on leave, offline-server key
  fetch, and so on) is a good checklist [V].

---

## 2. matrix-rust-sdk testing utilities (T0)

- **Published and usable downstream:** `matrix-sdk-test` 0.20.0 and
  `matrix-sdk-test-utils` 0.20.0 were published 2026-11-25 [V].
- **Enabling it:** `matrix_sdk::test_utils` is gated
  `#[cfg(any(test, feature = "testing"))]` [V]. The `testing` feature
  turns on `wiremock` (^0.6.5), `matrix-sdk-test`, `strass`, and the
  `matrix-sdk-base`/`sqlite` testing features [V].
- **wiremock:** `test_utils` re-exports `wiremock` so you get a
  semver-compatible version [V]. Put
  `matrix-sdk = { features = ["testing"] }` in kyubi's
  `[dev-dependencies]`.
- **What `MatrixMockServer` covers:** it wraps a `wiremock::MockServer`
  (`Deref`, `uri()`) [V] and has roughly 150 `mock_*` builders [V]:
  - `/sync` (stateful `SyncResponseBuilder`, `sync_joined_room()`);
  - **sliding sync**: `mock_sliding_sync().ok(msc4186::Response)` and
    `ok_and_run(...)`;
  - send and state, messages, context, relations, threads, media upload
    and download;
  - keys upload/query/claim, backups (`mock_room_keys_version`), secret
    storage, dehydrated devices;
  - login and register, `/versions` (`with_simplified_sliding_sync()`),
    well-known, receipts, push rules, spaces, profiles.
- **E2EE mocks:** `mocks/encryption.rs` [V]:
  - `set_up_alice_and_bob_for_encryption()` returns two real `Client`s
    with real Olm/Megolm crypto running against the mock.
  - `set_up_carl_for_encryption`, `set_up_new_device_for_encryption`,
    `exchange_e2ee_identities` and `exhaust_one_time_keys`.
  - `capture_put_to_device_traffic` /
    `sync_back_pending_to_device_messages` relay to-device messages, so
    verification and room-key sharing can run fully offline.
- **Fixtures in `matrix-sdk-test`:** `EventFactory`,
  `SyncResponseBuilder`, joined/invited/left/knocked room builders, and
  `async_test` [V]. There are also timeout assertion macros such as
  `assert_next_with_timeout!` and `assert_decrypted_message_eq!` [V].
- **Caveat:** `MockClientBuilder` pre-sets server versions and a
  hardcoded session, so it skips `/versions` [V]. If kyubi builds its
  *own* `Client` against `mock.uri()`, which it should for app-level
  tests, mount `mock_versions().with_simplified_sliding_sync().ok()`,
  `mock_who_am_i()` and the sliding-sync mock yourself [I].
- **Windows:** wiremock is pure tokio and hyper, so this tier should run
  natively on Windows [I].

---

## 3. Scripted peers

Use **matrix-sdk itself** in a `kyubi-e2e-peer` library inside the test
crate. It has the same crypto and sliding-sync stack, is typed, and
matrix-rust-sdk's own integration tests do exactly this with
`TestClientBuilder`: random usernames, optional sqlite store,
`with_enable_share_history_on_invite`, register-or-login [V].

Reject the alternatives:

- **matrix-commander** 8.0.6 (2026-07-02) is Python on matrix-nio [V].
  That means a second crypto implementation and a Python dependency; it
  is only useful as an interop smoke test [I].
- **Bots** add nothing that a peer library doesn't already do.

---

## 4. How other clients test

- **Element X iOS:** nightly `integration-tests.yml` runs a UI flow
  against a real host taken from repo secrets (`INTEGRATION_TESTS_HOST`,
  username, password) [V]. Flows that don't need a backend moved into
  mock-backed UI tests [S]. Its flake rate on `testUserFlow` has been
  high [S].
- **Element X Android:** Maestro E2E against a pre-made account on
  matrix.org, because "Element X does not allow account creation" [V,
  `.maestro/README.md`].
- **iamb (upstream):** CI runs `cargo test --locked`, and the only
  dev-dependency is `pretty_assertions`, so there are no homeserver
  tests [V]. A Codeberg fork adds opt-in real-server tests [S].
- **Fractal:** not verified; GNOME GitLab rejected automated fetches
  with HTTP 406.
- **Takeaway:** none of them runs a throwaway server. Only
  matrix-rust-sdk does (Synapse in Docker). Kyubi should copy the SDK,
  not the apps.

---

## 5. E2EE scenarios

Run them in T0 with the encryption mocks, and again in T1 against
Synapse with two or three matrix-sdk peers plus kyubi.

| Scenario | How to test it |
|---|---|
| Verification | A peer starts SAS or QR verification; kyubi accepts through named actions; assert both sides end up trusted. |
| Key backup and recovery | Enable recovery, log in a new kyubi device, restore, and assert old messages decrypt. |
| MSC4268 history sharing | Enabled by default in 0.20 and can be turned off with `with_enable_share_history_on_invite` [V]. Upstream tests cover share-on-invite, history visibility, withheld keys and backup download; they run against plain Synapse with no extra flags [V], so no server feature is needed [I]. |
| Key rotation | Rotation on leave or ban, matching the upstream test names [V]. |

---

## 6. Tor without the live network

- **Fake SOCKS5 recorder (every platform, every PR).** Write a small
  tokio SOCKS5 server in the test crate (roughly 150 lines, or build on
  `fast-socks5` 1.0.0 [V]). For each CONNECT it records the address type
  (domain or IP), host and port.
  - It forwards only the synthetic hostname `hs.test:80` (or `:443` with
    a test CA) to the real backend: the MatrixMockServer or the Docker
    port.
  - It refuses everything else with SOCKS reply `0x02` and records the
    attempt.
  - Kyubi's homeserver URL is `http://hs.test`. That name never
    resolves, so a direct connection can never quietly succeed.
- **Assertions:**
  1. Every CONNECT uses a domain address type, which proves `socks5h`
     (remote DNS). In reqwest 0.13.5, `socks5h`/`socks4a` map to
     `DnsResolve::Proxy` and `socks5` resolves locally [V].
  2. Every target is on the allowlist.
  3. Fail-closed: stop the proxy, then assert kyubi reports offline,
     wiremock `received_requests()` stays empty, and the OS-level
     capture (section 7) sees no other socket.
  4. Proxy configuration: matrix-sdk `ClientBuilder::proxy()` installs
     `reqwest::Proxy::all` [V]. Adding any proxy sets
     `auto_sys_proxy = false` [V], so `HTTP_PROXY`/`NO_PROXY` from the
     environment cannot reroute traffic. Add a test that runs with a
     hostile `ALL_PROXY` or `NO_PROXY` set.
  5. In Tor mode, also install a reqwest `dns_resolver` that panics [V],
     to catch local resolution.
- **GPUI:** the default `HttpClient` is `NullHttpClient` [V], so GPUI's
  image loading cannot leak unless kyubi installs a client. A test
  should assert that whatever client is installed is the proxied one.
- **Real Tor network (nightly, Linux only, optional).** Arti's CI uses
  **chutney** (`tests/chutney/{setup,init,integration-e2e}`, installed
  with pip from the Tor Project GitLab). It needs C `tor` relays [V].
  There is also a Shadow variant (`integration-e2e-shadow`) [V].
- **Open design question:** if kyubi embeds `arti-client` (0.48.0 [V])
  instead of using an external SOCKS hop, the fake-SOCKS tier only tests
  the transport abstraction. Pointing Arti at chutney would need a
  custom-authority network config [I], and `tor-rtmock` covers runtime
  mocking [V].

---

## 7. OS-level network-leak harness

### Linux (CI and dev)

1. Create a network namespace with `sudo ip netns add kyubi-leak`, bring
   up `lo`, and add a `dummy0` interface carrying the default route.
   - Don't use rootless `unshare` or `bwrap`: on Ubuntu 24.04 runners
     `kernel.apparmor_restrict_unprivileged_userns=1` breaks
     network-namespace loopback setup [S].
2. Run the fake SOCKS server and kyubi inside the namespace. The SOCKS
   server reaches the backend through a **Unix socket** bridged from the
   host with `socat UNIX-LISTEN:…,fork TCP:127.0.0.1:<hs-port>`. Unix
   sockets live on the filesystem, so the bridge crosses the namespace
   boundary [I].
3. Capture with `tcpdump -i dummy0`. Any packet at all is a leak,
   including DNS.
4. Also run `strace -f -e trace=%network`. Assert that every `connect()`
   goes to 127.0.0.1:SOCKS or to an allowlisted `AF_UNIX` path (Wayland,
   D-Bus). This also catches DNS over the systemd-resolved varlink
   socket, which tcpdump would miss [I].
5. Run the leak tier in a headless "core" mode or under Xvfb.
   Abstract-namespace X11 sockets are per network namespace [I].

### Windows (admin; runners are assumed to be admin [I])

1. Enable WFP auditing:
   `auditpol /set /subcategory:"Filtering Platform Connection" /success:enable /failure:enable`.
2. Run kyubi, then read Security events 5156 (allowed) and 5157
   (blocked) filtered by Application Name = kyubi.exe. Assert the only
   destination is 127.0.0.1:<socks> [S: event fields per Microsoft
   Learn]. Restore the audit policy afterwards.
3. Add a defence-in-depth outbound block rule for the kyubi.exe path on
   all remote addresses outside 127.0.0.0/8 [I]. Don't rely on the
   firewall for loopback, because loopback filtering is unreliable [I].
   The `hs.test` design already makes loopback bypass impossible.
4. DNS is resolved by the Dnscache service, so 5156 events attribute it
   to svchost, not kyubi [I]. Rely on the panicking reqwest resolver,
   and optionally the Microsoft-Windows-DNS-Client ETW log filtered by
   PID [I].
5. On a dev machine, gate this behind `--tier leak --elevated`, since it
   changes machine-wide policy.

---

## 8. Driving the live app

What is verified at zed@f126950 [V]:

- `App::build_action(name, json)`, `all_action_names()` and
  `action_schemas()`;
- `Window::dispatch_action`, `dispatch_keystroke` and
  `available_actions`;
- `TestAppContext`/`VisualTestContext` with `dispatch_action`,
  `simulate_keystrokes`, `simulate_input` and `run_until_parked`;
- executor `allow_parking()` / `forbid_parking()`;
- `gpui-pre` 0.3.14 and `gpui-component` 0.11.0 both expose
  `test-support`.

**Proposal [I]:** add a debug-only `e2e-control` cargo feature that
opens a localhost or named-pipe JSON-RPC channel with four methods:

- `actions()`
- `dispatch{name,args}`
- `snapshot()`, returning the tiling layout data, focus and visible
  timeline items as JSON
- `wait_for{predicate,timeout}`

That gives agents Playwright-style control of the real binary, without
screenshots. For in-process tests, run matrix-sdk on a dedicated tokio
thread and call `allow_parking()`. `run_until_parked` does not wait for
tokio IO [I].

---

## 9. Concrete layout

```text
xtask/                 # cargo xtask e2e [--tier mock|real|oauth|leak|all] [--server synapse|tuwunel|continuwuity] [--keep]
e2e/compose/           # synapse.yml (ci-start.sh patch), tuwunel.toml, continuwuity.toml, mas/ (postgres+mas+synapse)
e2e/scenarios/default.toml   # users, rooms, DMs, encrypted rooms, space, 500-msg room, pending invite
crates/kyubi-e2e/      # peer lib, fake SOCKS recorder, seeder bin, nextest tests
```

**What `cargo xtask e2e` does:**

1. Starts the stack with `docker compose -p kyubi-e2e-<runid> up -d` on
   random host ports, then polls `/_matrix/client/versions` until
   healthy.

2. Runs `kyubi-e2e-seed`. It registers users as `<name>-<runid>` per
   backend:
   - Synapse: dummy UIAA;
   - continuwuity and tuwunel: registration token;
   - MAS: `mas-cli`.

   It then creates rooms with matrix-sdk peers and writes
   `target/e2e/fixture.json` (homeserver URL, user IDs, passwords, room
   IDs).

3. Runs `cargo nextest run -p kyubi-e2e` with JUnit output.

4. Copies the server logs to `target/e2e/artifacts/` and runs
   `docker compose down -v` unless `--keep` is set.

**tuwunel** (key names from the v2.1.0 example config; check them with
`error_on_unknown_opts`):

```toml
[global]
server_name = "hs.test"
database_path = "/var/lib/tuwunel"
address = ["0.0.0.0"]
port = 8008
[global.registration]
enable = true
token = "e2e-token"
```

**continuwuity:**

```toml
[global]
server_name = "hs.test"
database_path = "/var/lib/continuwuity"
address = ["0.0.0.0"]
port = 8008
allow_registration = true
registration_token = "e2e-token"
allow_federation = false
```

**CI:**

- **Linux:** T0 + T1 (Synapse v1.151 and v1.166) + T3 on every PR;
  tuwunel, continuwuity and MAS nightly.
- **Windows:** T0 + T3 (fake SOCKS in front of `MatrixMockServer`) on
  every PR.
- **macOS:** T0.

## Key facts

- matrix-sdk, matrix-sdk-test and matrix-sdk-test-utils 0.20.0 are
  published on crates.io (2026-11-25). (read-source-or-docs)
  <https://crates.io/api/v1/crates/matrix-sdk-test>
- matrix_sdk::test_utils is gated #[cfg(any(test, feature =
  "testing"))]. The testing feature enables wiremock ^0.6.5,
  matrix-sdk-test and strass, and test_utils re-exports wiremock.
  (read-source-or-docs)
  <<https://raw.githubusercontent.com/matrix-org/matrix-rust-sdk/matrix-sdk-0.20.0/crates/matrix-sdk/src/lib.rs>
  and src/test_utils/mod.rs; crates.io matrix-sdk 0.20.0 features>
- MatrixMockServer mocks the sliding sync endpoint POST
  /_matrix/client/unstable/org.matrix.simplified_msc3575/sync with
  ok(msc4186::Response) and ok_and_run. Its /versions mock offers
  with_simplified_sliding_sync(). (read-source-or-docs) (source:
  matrix-rust-sdk tag matrix-sdk-0.20.0
  crates/matrix-sdk/src/test_utils/mocks/mod.rs)
- The MatrixMockServer encryption extension provides
  set_up_alice_and_bob_for_encryption, set_up_new_device_for_encryption,
  exchange_e2ee_identities and to-device capture/sync-back helpers for
  offline E2EE tests. The oauth() mocks cover server metadata,
  registration, device authorization, token and revocation.
  (read-source-or-docs) (source: matrix-sdk-0.20.0
  src/test_utils/mocks/encryption.rs and mocks/oauth.rs)
- matrix-rust-sdk integration tests run against Synapse in Docker with a
  ci-start.sh patch (open registration without verification, all rc_*
  limits raised to 1000) and register with m.login.dummy. CI uses
  ghcr.io/matrix-org/synapse-service:v1.117.0, and the local Dockerfile
  pins matrixdotorg/synapse:v1.151.0. (read-source-or-docs) (source:
  matrix-rust-sdk tag matrix-sdk-0.20.0
  testing/matrix-sdk-integration-testing/assets/* and
  .github/workflows/ci.yml)
- Synapse v1.166.0 is the latest release (2026-11-24). msc3575_enabled
  defaults to True and /versions advertises
  org.matrix.simplified_msc3575. experimental_features.msc3861 was
  removed in favour of the matrix_authentication_service section.
  (read-source-or-docs) (source: element-hq/synapse v1.166.0
  synapse/config/experimental.py, rust/src/handlers/versions.rs, docs
  config_documentation.md)
- Running Synapse natively on Windows is not officially supported; the
  docs recommend WSL. (read-source-or-docs) (source: element-hq/synapse
  v1.166.0 docs/setup/installation.md)
- matrix-sdk 0.20 VersionBuilder supports Discover, DiscoverStable and
  DiscoverUnstable and knows the org.matrix.simplified_msc3575.stable
  flag. None of Synapse v1.166, tuwunel v2.1.0 or continuwuity v26.9.4
  advertises the .stable flag. (read-source-or-docs) (source:
  matrix-sdk-0.20.0 src/sliding_sync/client.rs; server versions sources)
- tuwunel v2.1.0 advertises org.matrix.simplified_msc3575 (plus msc4262
  and msc4538), ships a built-in OAuth/OIDC authorization server
  (MSC3861, MSC2964-2967, MSC4341 and more), publishes Linux-only
  binaries, and moved registration to [global.registration]
  enable/token. (read-source-or-docs) (source: matrix-construct/tuwunel
  v2.1.0 src/api/client/versions.rs, docs/authentication/oidc-server.md,
  tuwunel-example.toml, release assets)
- continuwuity v26.9.4 advertises org.matrix.simplified_msc3575, has a
  native OAuth layer ([global.oauth] compatibility_mode, default hybrid)
  and upstream-OIDC delegation, and ships Linux-only binaries. Open
  registration requires the compile-time 'openreg' feature, so prebuilt
  images need registration_token. (read-source-or-docs) (source:
  forgejo.ellis.link continuwuation/continuwuity v26.9.4
  src/core/matrix/versions.rs, conduwuit-example.toml,
  src/api/client/oauth/)
- MAS v1.30.0 supports only Synapse >=1.136.0, requires PostgreSQL,
  ships Linux-only CLI binaries, and offers mas-cli manage register-user
  and issue-compatibility-token for headless seeding. /login, /logout
  and /refresh must be proxied to MAS for the compatibility layer.
  (read-source-or-docs) (source:
  element-hq/matrix-authentication-service v1.30.0
  docs/setup/homeserver.md, docs/setup/database.md,
  docs/reference/cli/manage.md)
- Complement is a homeserver black-box test suite (Go and Docker), so it
  is not for client testing. Complement-Crypto tests rust SDK FFI and JS
  SDK clients for E2EE. (read-source-or-docs) (source:
  matrix-org/complement and matrix-org/complement-crypto READMEs)
- Element X iOS integration tests run nightly against a real host from
  repo secrets. Element X Android Maestro tests use a pre-existing
  matrix.org account. Upstream iamb CI runs only cargo test, with
  pretty_assertions as its only dev-dependency. (read-source-or-docs)
  (source: element-x-ios .github/workflows/integration-tests.yml;
  element-x-android .maestro/README.md; ulyssa/iamb Cargo.toml and
  ci.yml)
- reqwest 0.13.5 maps socks5h/socks4a to proxy-side DNS resolution,
  while socks5 resolves locally. Adding a proxy sets
  auto_sys_proxy=false, so environment proxies are ignored. matrix-sdk's
  proxy() uses reqwest::Proxy::all. (read-source-or-docs) (source:
  reqwest-0.13.5 src/connect.rs, src/async_impl/client.rs;
  matrix-sdk-0.20.0 src/http_client/native.rs)
- GPUI at zed@f126950 defaults to NullHttpClient and exposes
  App::build_action(name, json), all_action_names,
  Window::dispatch_action/dispatch_keystroke/available_actions, and
  TestAppContext/VisualTestContext dispatch_action/simulate_keystrokes,
  plus executor allow_parking. (read-source-or-docs) (source:
  zed-industries/zed f126950 crates/gpui/src/app.rs, window.rs,
  app/test_context.rs, executor.rs)
- Arti's CI uses chutney (tests/chutney setup/init/integration-e2e) and
  a Shadow variant to run test Tor networks. (read-source-or-docs)
  (source: gitlab.torproject.org tpo/core/arti tests/chutney)
- GitHub-hosted Windows runners cannot run Linux containers or service
  containers. (search-snippet-only)
  <<https://github.com/actions/runner/issues/904> and community
  discussion 187246>
- Ubuntu 24.04 runners set
  kernel.apparmor_restrict_unprivileged_userns=1, which breaks rootless
  unshare/bwrap network namespaces. (search-snippet-only)
  <https://github.com/actions/runner-images/issues/10443>
- Windows Security event 5156/5157 (Filtering Platform Connection)
  records per-connection Application Name and destination address/port
  once auditing is enabled with auditpol. (search-snippet-only)
  <https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-10/security/threat-protection/auditing/event-5156>
- On Windows, DNS lookups are attributed to the Dnscache service rather
  than the app, and Windows Firewall loopback filtering is unreliable,
  so the leak harness should rely on an unresolvable hs.test host plus
  an in-app panicking DNS resolver. (inferred) (source: design
  reasoning)

## Open questions

- Does kyubi use an external Tor SOCKS hop or embed arti-client? This
  decides whether the fake SOCKS recorder covers the real path, or
  whether a transport abstraction plus a chutney custom-authority config
  is needed.
- Is the Synapse v1.166 plus matrix-sdk 0.20 pairing stable? Upstream
  only tests v1.117 (CI) and v1.151 (local Dockerfile).
- Does Synapse's shared-secret admin registration still work with MAS
  enabled? Not checked; the recommendation uses mas-cli instead.
- Exact TUWUNEL_ env var names for nested 2.x keys, and whether
  authentication.login.with_password defaults to true. Use a TOML file
  with error_on_unknown_opts to check.
- Do WFP 5156 events include loopback connections, and do GitHub Windows
  runners allow auditpol and firewall changes? Both are inferred and
  need a first CI run to confirm.
- How do Fractal's tests work? GNOME GitLab rejected automated fetches
  (HTTP 406), so this is unverified.
- Can matrix-sdk 0.20 register with m.login.registration_token through
  UIAA against continuwuity and tuwunel without custom code? Inferred
  from ruma support, not tested.
- How should the OAuth system-browser flow behave in Tor mode? Opening
  the system browser to the issuer bypasses kyubi's proxy, which is a
  design-level leak to decide on.
