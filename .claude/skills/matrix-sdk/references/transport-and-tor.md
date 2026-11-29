# Transport and Tor

How Matrix traffic leaves kyubi: `kyubi-net`'s one constructor, the four
network policies, SOCKS isolation per account, timeouts, redirects and
tests. The design and its status are in
[privacy-and-security.md, Tor](../../../../docs/privacy-and-security.md#tor);
that document decides (D5, D6, D23). Paths: matrix-sdk relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`;
reqwest relative to the `reqwest` 0.13.5 crate source (the version
matrix-sdk 0.20.0 pins, root `Cargo.toml` L69). Read on 2026-11-28.
Snippets have **not been compiled**.

Decision IDs (D4, D12, ...) refer to
[architecture.md](../../../../docs/architecture.md#decision-records) and
Q-numbers to
[open-questions.md](../../../../docs/open-questions.md).

## Contents

- [The constructor](#the-constructor)
- [Network policies](#network-policies)
- [SOCKS5h with per-account credentials](#socks5h-with-per-account-credentials)
- [Timeouts with a custom client](#timeouts-with-a-custom-client)
- [Redirects and authenticated media](#redirects-and-authenticated-media)
- [Dependencies and features](#dependencies-and-features)
- [Testing transport](#testing-transport)

## The constructor

Whether a request may leave, and by which route, is a `kyubi-core`
decision (`kyubi-core::egress`) over the account's network policy, the
destination class, the transport (TCP or UDP), the settings in force and
the stage: onboarding before an account exists, or a running account
([D16](../../../../docs/architecture.md#decision-records)). Its answer
is an `EgressPermit`, which `kyubi-net` requires to build or use a
client. `kyubi-net` maps the answer onto reqwest builder calls; it does
not choose a route itself.

**Status: decided** that only
`kyubi_net::make_http_client(EgressPermit)` builds a `reqwest::Client`
(architecture boundary 3). **Proposed** (a detail in
privacy-and-security.md): only `kyubi_matrix::account::build_client`
builds a `matrix_sdk::Client`, always with `.http_client(..)`. The
recipe is
[privacy-and-security.md, The one HTTP client constructor](../../../../docs/privacy-and-security.md#the-one-http-client-constructor):

```rust
// kyubi-net (planned). Common to every policy. Not compiled.
let b = reqwest::Client::builder()
    .user_agent(SDK_DEFAULT_USER_AGENT)        // D23: "matrix-rust-sdk", matrix-sdk 0.20.0's own default; a test checks it
    .min_tls_version(reqwest::tls::Version::TLS_1_2)
    .referer(false)                            // reqwest's default is true
    .connect_timeout(..).read_timeout(..);     // values open, see Timeouts
// tor: exactly one proxy, nothing else. tor-external uses the user's host:port.
let b = b.proxy(reqwest::Proxy::all(format!("socks5h://{u}:{p}@127.0.0.1:{port}"))?);
// proxy:  b.proxy(Proxy::all(user_url)?), with the URL the user entered.
// direct: b.no_proxy()
```

Why each line, from source:

- `http_client()` makes matrix-sdk ignore its own proxy, user agent,
  certificate and TLS settings (`matrix-sdk/src/client/builder/mod.rs`
  L488–499). The SDK's own client would send UA `matrix-rust-sdk` and
  set TLS 1.2 minimum (`matrix-sdk/src/http_client/native.rs` L242–247),
  so both are set here. D23 has kyubi send exactly that UA, so it passes
  for any client that lets the SDK build its HTTP client. The SDK
  exports no constant for it; the value is a string literal in
  `native.rs`. `SDK_DEFAULT_USER_AGENT` is therefore a `kyubi-net`
  constant with that value, and a test compares it with the literal in
  the pinned SDK source, so it fails when an SDK bump changes the
  default
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#the-one-http-client-constructor)).
  D23 also keeps the rustls configuration and `Accept-Encoding` that
  matrix-sdk's default feature set produces, with no post-quantum or
  cipher changes of kyubi's own (Q105 answered no).
- `ClientBuilder::proxy` (matrix-sdk) is documented "only HTTP proxies"
  (builder L432) and implemented with `reqwest::Proxy::all` (native.rs
  L271). It is on the clippy `disallowed-methods` list with
  `user_agent`, because both are ignored once `http_client` is set.
- reqwest's `.proxy(..)` and `.no_proxy()` both turn off the automatic
  system proxy matcher; without either, `build()` pushes
  `ProxyMatcher::system()` (reqwest `src/async_impl/client.rs` L417–418,
  L1423–1440).
- `.referer(true)` is reqwest's default (L1400); it would send the
  previous URL on redirects.

Every non-test request matrix-sdk 0.20 makes, including discovery,
`/versions`, sync, media, OAuth and QR-login rendezvous, uses the client
passed to `http_client`
([research/tor-privacy.md §2.2](../../../../docs/research/tor-privacy.md)).

## Network policies

| Policy | reqwest builder | DNS | Never |
|---|---|---|---|
| `tor` | one `Proxy::all("socks5h://u:p@127.0.0.1:port")` to `kyubi-tor` | at the Tor exit | `socks5://`, `localhost`, a second proxy, `Proxy::custom` |
| `tor-external` | one `Proxy::all("socks5h://u:p@host:port")` to the user's Tor | at the Tor exit | anything but `socks5h` |
| `proxy` | `Proxy::all(user_url)` (`http`, `https`, `socks5h`) | at the proxy | `socks5`, `socks4`, the OS or environment proxy |
| `direct` | `.no_proxy()` | local resolver | relying on the default (system proxy) |

Fail closed (D6): if the SOCKS endpoint is down, requests fail and
nothing retries outside the proxy. Two reqwest behaviours make the
"exactly one `Proxy::all`" rule load-bearing (checked in reqwest 0.13.5
by
[privacy-and-security.md](../../../../docs/privacy-and-security.md#fail-closed-rules)):

- a destination no proxy intercepts falls through to a direct
  connection;
- `Proxy::custom` returning `None` or an error goes direct.

`unix_socket` and `windows_named_pipe` on the reqwest builder clear
every proxy; both are disallowed.

**No implicit network configuration
([D20](../../../../docs/architecture.md#decision-records), decided).**
kyubi never takes a proxy, resolver or route from the environment or the
OS without being told to. Each client gets exactly one `Proxy::all` or
`.no_proxy()`. An environment variable such as `TOR_SOCKS_HOST` may
pre-fill the onboarding form, never change a running account. reqwest's
`system-proxy` feature stays off, and cargo-deny bans it
([dependencies.md](../../../../docs/dependencies.md)). A later "use the
OS proxy" option would read the OS setting in kyubi's own code, show it,
and pass it as an explicit `Proxy::all`; it is not in the first release
([privacy-and-security.md, Network policies](../../../../docs/privacy-and-security.md#network-policies)).

Which policies an account may have, whether it may start, and whether a
proxy URL's scheme is acceptable are one `kyubi-core` function over
plain data. The shell splits each URL into scheme and host with a URL
library before the call, and `kyubi-net` never re-checks the rules.

## SOCKS5h with per-account credentials

- **DNS.** reqwest maps `socks5` and `socks4` to local resolution and
  `socks5h` and `socks4a` to proxy-side resolution (reqwest
  `src/connect.rs` L540–541). Only `socks5h` is allowed.
- **Credentials.** The URL's userinfo becomes SOCKS5 username/password
  auth (`src/connect.rs` L1955–1960, via hyper-util's matcher;
  [research/tor-privacy.md §1.3](../../../../docs/research/tor-privacy.md)).
  `kyubi-tor` maps each (user, pass) pair to that account's
  `TorClient::isolated_client()`, so no two accounts share a circuit
  (D6). The credentials are 128-bit random values per account, passed to
  the helper over stdin, never in arguments or environment
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#the-kyubi-tor-helper)).
- **Host.** `127.0.0.1` literally. `localhost` would resolve locally and
  may pick `::1`.
- **Percent-encoding (proposed).** Credentials go in a URL, so generate
  them from an unreserved alphabet (hex) rather than escaping.
- **One client per account.** Connection pools and TLS session caches
  live in the `reqwest::Client`; sharing one would let a server see two
  accounts on one connection and would merge their circuits.
- **Rebuilding.** The helper's port can change when it restarts. The
  account's reqwest client and `matrix_sdk::Client` are rebuilt with the
  new URL, or held behind the proposed connect gate
  ([privacy-and-security.md, Fail-closed rules](../../../../docs/privacy-and-security.md#fail-closed-rules)).
- **Outside the SDK.** The OAuth/SSO browser hop, calls (WebRTC) and any
  webview bypass the proxy. They are disabled or replaced for Tor
  accounts
  ([privacy-and-security.md](../../../../docs/privacy-and-security.md#login-without-leaving-tor)).
  Each is a path in the
  [egress inventory](../../../../docs/privacy-and-security.md#the-inventory)
  with its route per policy (D16). A path to the account's own
  homeserver needs only its row. A new path to any other host passes the
  [third-party egress review](../../../../docs/privacy-and-security.md#third-party-egress-review)
  before merge: off by default, through `kyubi-net`, its own isolation
  token per destination over Tor, a statement of what the third party
  learns, and its row.
- **Onion homeservers** (`http://….onion`): untested end to end
  ([Q14](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

## Timeouts with a custom client

**Status: open, partly answered from source on 2026-11-28, untested**
([Q41](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
Q41's partial answer is the first three rows: `RequestConfig::timeout`
applies per request to a custom client, `read_timeout` reaches only
clients the SDK builds itself, and media downloads use `Duration::MAX`.
A test still has to confirm them. The sliding-sync row and the reqwest
precedence below were also read in source and are not tested.

| Timeout | Applies to a custom client? | Where |
|---|---|---|
| `RequestConfig::timeout` (default 30 s) | yes, set per request with `request.timeout_mut()` | `matrix-sdk/src/http_client/native.rs` L319; default `http_client/mod.rs` L51 |
| `RequestConfig::read_timeout` | no; copied into the client only when the SDK builds it | `client/builder/mod.rs` L709–713 (`apply_timeouts` only on the `HttpConfig::Settings` arm), `native.rs` L235–238 |
| Media download | per-request `Duration::MAX` | `matrix-sdk/src/media.rs` L822–828 |
| Sliding sync request | per-request poll timeout + network timeout, 30 s + 30 s by default | `matrix-sdk/src/sliding_sync/mod.rs` L593; `sliding_sync/builder.rs` L53–54 |

In reqwest a per-request total timeout takes precedence over the
client's (`total_timeout.fetch(&extensions)`, `src/async_impl/client.rs`
L2670–2676). So:

- Do not set a client-wide `.timeout(..)` in `kyubi-net`; the SDK sets
  totals per request.
- `connect_timeout` and `read_timeout` belong on the reqwest builder. A
  `read_timeout` shorter than the sliding-sync long-poll would likely
  cut every idle poll, because the server sends nothing until it has
  data or the poll expires (inferred, untested).
- Tor circuits take seconds to build. The timeout values for Tor
  accounts, and whether `RequestConfig` should be tuned per policy with
  `ClientBuilder::request_config` (builder L425), are not chosen; they
  wait on Q41's test.

## Redirects and authenticated media

- Authenticated media endpoints may answer 307/308 to another host such
  as a CDN
  ([research/tor-privacy.md §3](../../../../docs/research/tor-privacy.md)).
- reqwest's default policy follows up to 10 redirects (`src/redirect.rs`
  L161–163). On a change of host, port or scheme it removes
  `Authorization`, `Cookie`, `Cookie2`, `Proxy-Authorization` and
  `WWW-Authenticate` (L239–252), so the access token does not reach the
  CDN.
- `Proxy::all` covers the redirect target too, so a Tor account's CDN
  fetch stays inside Tor.
- `.referer(false)` keeps the previous URL out of the redirected
  request.
- matrix-sdk's `DefaultMediaFetcher` falls back to the deprecated `/v3`
  unauthenticated media endpoints when `/versions` lacks authenticated
  media (`matrix-sdk/src/media.rs` L833–915).
  [privacy-and-security.md](../../../../docs/privacy-and-security.md#matrix-leak-controls)
  requires authenticated media only. Enforcing it needs a kyubi
  `MediaFetcher` installed with `ClientBuilder::media_fetcher` (builder
  L201) or `Client::set_media_fetcher` (`client/mod.rs` L4477). That
  fetcher is proposed; its design is open
  ([Q73](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
- Never pass a media URL to GPUI or the OS. Fetch bytes through the
  account's `client.media()` and hand them over decoded.

## Dependencies and features

- `kyubi-net` depends on `reqwest` 0.13 with the `socks` feature. It
  must resolve to the same `reqwest` as matrix-sdk, because
  `http_client` takes that crate's `reqwest::Client` type (matrix-sdk
  also re-exports it as `matrix_sdk::reqwest`, `matrix-sdk/src/lib.rs`
  L36).
- matrix-sdk's `socks` feature is `reqwest/socks`
  (`crates/matrix-sdk/Cargo.toml` `[features]`). Enabling it on either
  crate turns it on for both.
- matrix-sdk's default `rustls-aws-lc-rs` enables `reqwest/rustls`. Do
  not add a second TLS backend (`native-tls`) in `kyubi-net`; Cargo
  would unify both in.
- Do not enable reqwest's `cookies` or `hickory-dns` features
  ([privacy-and-security.md, Pitfalls](../../../../docs/privacy-and-security.md#pitfalls-checklist)).

## Testing transport

Tests in `kyubi-net` and `kyubi-matrix`, all hermetic (no real network):

- **`tor_policy_never_connects_directly`** (designed in
  [privacy-and-security.md](../../../../docs/privacy-and-security.md#fail-closed-rules)):
  a fake SOCKS5 server and a plain listener; requests to every URL shape
  kyubi uses; the plain listener sees nothing, before and after the
  SOCKS server stops.
- **Domain names reach the proxy.** The fake SOCKS5 server asserts that
  each CONNECT uses address type 0x03 (domain name), never an IP literal
  resolved by kyubi, for DNS destinations.
- **Per-account credentials.** Two accounts' clients present different
  username/password pairs; a request with unknown credentials is
  refused.
- **Headers.** Against `MatrixMockServer` (matrix-sdk feature `testing`,
  `matrix-sdk/src/test_utils/mocks/mod.rs` L198), with the `Client`
  built by `kyubi_matrix::account::build_client` for a `direct` account
  pointed at `server.uri()`
  ([client-and-sync.md](client-and-sync.md#testing-an-actor-against-a-mock-homeserver)):
  every request carries `User-Agent: matrix-rust-sdk` and no `Referer`,
  the header set matches its golden value, no request body or header
  contains `kyubi`, and a password login sends no
  `initial_device_display_name` (D23). A ClientHello fingerprint is
  checked against its golden value in CI as well. `MockClientBuilder`
  would not test this, because it never calls `kyubi-net`. The mock
  server's plain-HTTP loopback URL passes the `.onion`-only `http://`
  check through the core's harness allowlist (proposed, pending
  [Q74](../../../../docs/open-questions.md#settled-by-a-test-or-prototype);
  [client-and-sync.md](client-and-sync.md#testing-an-actor-against-a-mock-homeserver)).
- **Route decisions.** The `kyubi-core` egress decision is covered by
  its proofs (D16); these tests check only that `kyubi-net` carries each
  answer out.
- **System proxy ignored.** With `HTTP_PROXY`/`ALL_PROXY` set in the
  test process to a listener, a `direct` client never connects to it.
- **Redirect.** A mock media endpoint answering 307 to a second host:
  the second request has no `Authorization` header and, for a Tor
  client, goes through the fake SOCKS server.
