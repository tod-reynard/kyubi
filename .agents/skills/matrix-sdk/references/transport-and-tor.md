# Transport and Tor

How Matrix traffic leaves the process: one HTTP client constructor,
network policies, SOCKS isolation per account, timeouts, redirects,
reqwest features and tests. Paths: matrix-sdk relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`;
reqwest relative to the `reqwest` 0.13.5 crate source (the version
matrix-sdk 0.20.0 pins, root `Cargo.toml` L69). Read on 2026-11-28.
Snippets have **not been compiled**.

## Contents

- [The constructor](#the-constructor)
- [Network policies](#network-policies)
- [SOCKS5h with per-account credentials](#socks5h-with-per-account-credentials)
- [Timeouts with a custom client](#timeouts-with-a-custom-client)
- [Redirects and authenticated media](#redirects-and-authenticated-media)
- [Dependencies and features](#dependencies-and-features)
- [Testing transport](#testing-transport)

## The constructor

Recommended: one function builds every `reqwest::Client`, and one
function builds every `matrix_sdk::Client`, always with
`.http_client(..)`. Enforce the first with clippy `disallowed-methods`
on `reqwest::Client::new`, `reqwest::Client::builder` and `reqwest::get`
everywhere else, and add `matrix_sdk::ClientBuilder::proxy` and
`::user_agent` to the list, because both are ignored once `http_client`
is set. If the project keeps a pure or verified core, the decision
whether a request may leave and by which route (from the account's
network policy, the destination, the transport and the stage, such as
onboarding before the account exists) belongs there, and the constructor
only maps its answer onto reqwest builder calls.

```rust
// The project's HTTP client constructor. Common to every policy. Not compiled.
let b = reqwest::Client::builder()
    .user_agent(USER_AGENT)                    // e.g. "matrix-rust-sdk", the SDK's own default
    .min_tls_version(reqwest::tls::Version::TLS_1_2)
    .referer(false)                            // reqwest's default is true
    .connect_timeout(..).read_timeout(..);     // values: see Timeouts
// Tor: exactly one proxy, nothing else.
let b = b.proxy(reqwest::Proxy::all(format!("socks5h://{u}:{p}@127.0.0.1:{port}"))?);
// Proxy:  b.proxy(Proxy::all(user_url)?), with the URL the user entered.
// Direct: b.no_proxy()
```

Why each line, from source:

- `http_client()` makes matrix-sdk ignore its own proxy, user agent,
  certificate and TLS settings (`matrix-sdk/src/client/builder/mod.rs`
  L488–499). The SDK's own client would send UA `matrix-rust-sdk` and
  set TLS 1.2 minimum (`matrix-sdk/src/http_client/native.rs` L242–247),
  so set both here. reqwest 0.13.5's `ClientBuilder::new()` inserts only
  `Accept: */*`: no User-Agent, `Accept-Language` or `Cookie`.
  matrix-sdk adds `Authorization`, `Content-Type` on requests with a
  body and `Content-Length` on streamed uploads. A client that sends
  exactly `matrix-rust-sdk` passes for any client that lets the SDK
  build its HTTP client. The SDK exports no constant for it; the value
  is a string literal in `native.rs`. Hold it as your own constant, and
  test it against the literal in the pinned SDK source so the test fails
  when an SDK bump changes the default.
- `ClientBuilder::proxy` (matrix-sdk) is documented "only HTTP proxies"
  (builder L432) and implemented with `reqwest::Proxy::all` (native.rs
  L271).
- reqwest's `.proxy(..)` and `.no_proxy()` both turn off the automatic
  system proxy matcher; without either, `build()` pushes
  `ProxyMatcher::system()` (reqwest `src/async_impl/client.rs` L417–418,
  L1423–1440).
- `.referer(true)` is reqwest's default (L1400); it would send the
  previous URL on redirects.
- Since 0.21.0 the SDK's own client sends HTTP/2 pings:
  `http2_keep_alive_interval` 10 s, `http2_keep_alive_timeout` 5 s and
  `http2_keep_alive_while_idle(true)` (`src/http_client/native.rs`
  L199–269, read 2027-01-01). A client passed to `http_client` sends
  none until you set the same three, and then a connection that died
  with a network change hangs until a request times out. 5 s is too
  short for an upload on a slow line: the ping waits behind up to a
  whole flow-control window, and nothing else counts as read meanwhile
  (seen in a test at 100 kB a second).
- To blend in with other matrix-sdk clients, leave the rustls
  configuration, TLS provider and every other `http2_*` option at what
  matrix-sdk's default features produce, and never call
  `http1_title_case_headers`. Every hyper client shares one HTTP/2
  fingerprint (hyper 1.11.0 defaults, measured for reqwest 0.11 to 0.13,
  recorded 2026-11-28); changing an option moves the client into a
  population of its own.

Every non-test request matrix-sdk 0.20 makes, including discovery,
`/versions`, sync, media, OAuth (`authentication/oauth/mod.rs` L287) and
QR-login rendezvous (`qrcode/login.rs` L444, `grant.rs` L409,
`rendezvous_channel/mod.rs` L78), uses the client passed to
`http_client`; the bare `reqwest::Client::new()` calls are all inside
`#[cfg(test)]` modules (checked 2026-11-28).

## Network policies

Four policies cover the usual cases. Name them however the project does.

| Policy | reqwest builder | DNS | Never |
|---|---|---|---|
| Tor through a bundled helper | one `Proxy::all("socks5h://u:p@127.0.0.1:port")` | at the Tor exit | `socks5://`, `localhost`, a second proxy, `Proxy::custom` |
| Tor the user runs | one `Proxy::all("socks5h://u:p@host:port")` | at the Tor exit | anything but `socks5h` |
| User's proxy | `Proxy::all(user_url)` (`http`, `https`, `socks5h`) | at the proxy | `socks5`, `socks4`, the OS or environment proxy |
| Direct | `.no_proxy()` | local resolver | relying on the default (system proxy) |

Fail closed: if the SOCKS endpoint is down, requests fail and nothing
retries outside the proxy. Two reqwest 0.13.5 behaviours make the
"exactly one `Proxy::all`" rule load-bearing:

- a destination no proxy intercepts falls through to a direct connection
  (`connect_with_maybe_proxy(dst, false)` in `src/connect.rs`);
  `Proxy::all` matches `http` and `https`
  ([reqwest `Proxy` docs](https://docs.rs/reqwest/0.13.5/reqwest/struct.Proxy.html)),
  so make no request with another scheme;
- `Proxy::custom` whose closure returns `None` or `Some(Err(_))`, or a
  URI without scheme or host, makes `Custom::call` return `None`, and
  the request goes direct (`src/proxy.rs`). One bug in that closure
  breaks fail-closed, so do not use it to follow a changing port.

`unix_socket` and `windows_named_pipe` on the reqwest builder clear
every proxy; never set them on a proxied client. A `connector_layer`
that refuses connections while a gate is closed wraps the inner
connector that holds the proxy loop (`src/connect.rs`,
`ConnectorBuilder::build`), so it could act as a second barrier; that is
untested.

No implicit network configuration: take no proxy, resolver or route from
the environment or the OS without being told to. Each client gets
exactly one `Proxy::all` or `.no_proxy()`. An environment variable such
as `TOR_SOCKS_HOST` may pre-fill an onboarding form, never change a
running account. Keep reqwest's `system-proxy` feature off (cargo-deny
can ban it). A "use the OS proxy" option should read the OS setting in
the application's own code, show it, and pass it as an explicit
`Proxy::all`.

Which policies an account may have, and whether a proxy URL's scheme is
acceptable, is a decision over plain data: split each URL into scheme
and host with a URL library first. An account whose homeserver is a
`.onion` address can only use a Tor policy.

## SOCKS5h with per-account credentials

- **DNS.** reqwest maps `socks5` and `socks4` to local resolution and
  `socks5h` and `socks4a` to proxy-side resolution (reqwest
  `src/connect.rs` L540–541). Allow only `socks5h`. Disallow
  `ToSocketAddrs`, `lookup_host` and hickory on Tor paths, and keep
  reqwest's `hickory-dns` feature off.
- **Credentials.** The URL's userinfo becomes SOCKS5 username/password
  auth: hyper-util 0.1.21 parses it into `Auth::Raw(user, pass)`
  (`src/client/proxy/matcher.rs` L362–375) and reqwest passes it to
  `SocksV5::with_auth` (`src/connect.rs` L1955–1960). A SOCKS bridge can
  map each (user, pass) pair to that account's
  [`TorClient::isolated_client()`](https://docs.rs/arti-client/0.48.0/arti_client/struct.TorClient.html#method.isolated_client),
  whose handles "share internal state and configuration, but their
  streams will never share circuits"; Arti's own SOCKS proxy derives its
  isolation key from SOCKS auth the same way
  (`crates/arti/src/proxy/socks.rs`; both read at arti-client 0.48.0 on
  2026-11-28). Use 128-bit random credentials per account, compare them
  in constant time, refuse unknown ones, and pass them to a helper
  process over stdin, never in arguments or environment.
- **Host.** `127.0.0.1` literally. `localhost` would resolve locally and
  may pick `::1`.
- **Percent-encoding.** Credentials go in a URL, so generate them from
  an unreserved alphabet (hex) rather than escaping.
- **One client per account.** Connection pools and TLS session caches
  live in the `reqwest::Client`; sharing one would let a server see two
  accounts on one connection and would merge their circuits.
- **Rebuilding.** A helper's port can change when it restarts. Rebuild
  the account's reqwest client and `matrix_sdk::Client` with the new
  URL, or hold connections behind a gate.
- **Outside the SDK.** The OAuth/SSO browser hop, calls (WebRTC, TURN;
  UDP cannot go over Tor) and any webview bypass the proxy. Disable or
  replace them for Tor accounts. Any new path to a host other than the
  account's homeserver should be off by default, go through the same
  constructor with its own isolation token per destination over Tor, and
  state what the third party learns.
- **Onion homeservers** (`http://….onion`): matrix-sdk discovery and
  login through a SOCKS bridge are untested end to end.
- Arti and matrix-sdk in one Cargo graph: at arti-client 0.48 and
  matrix-sdk 0.20 the graph does not resolve, because both pull
  `libsqlite3-sys` with `links = "sqlite3"` at different versions
  (checked 2026-11-28 with `cargo generate-lockfile`). A Tor helper
  process avoids the conflict; re-check on each Arti release.
  arti-client 0.49 (2026-12-01) takes rusqlite below 0.43, so it
  resolves with matrix-sdk 0.20 (rusqlite 0.41). It does with 0.21
  (rusqlite 0.43) too, as two rusqlites on one libsqlite3-sys 0.40
  (checked 2026-12-23 with `cargo generate-lockfile`).

## Timeouts with a custom client

Read from source on 2026-11-28, **untested**. A test still has to
confirm each row.

| Timeout | Applies to a custom client? | Where |
|---|---|---|
| `RequestConfig::timeout` (default 30 s) | yes, set per request with `request.timeout_mut()` | `matrix-sdk/src/http_client/native.rs` L319; default `http_client/mod.rs` L51 |
| `RequestConfig::read_timeout` | no; copied into the client only when the SDK builds it | `client/builder/mod.rs` L709–713 (`apply_timeouts` only on the `HttpConfig::Settings` arm), `native.rs` L235–238 |
| Media download | per-request `Duration::MAX` | `matrix-sdk/src/media.rs` L822–828 |
| Sliding sync request | per-request poll timeout + network timeout, 30 s + 30 s by default | `matrix-sdk/src/sliding_sync/mod.rs` L593; `sliding_sync/builder.rs` L53–54 |

In reqwest a per-request total timeout takes precedence over the
client's (`total_timeout.fetch(&extensions)`, `src/async_impl/client.rs`
L2670–2676). So:

- Do not set a client-wide `.timeout(..)`; the SDK sets totals per
  request.
- `connect_timeout` and `read_timeout` belong on the reqwest builder. A
  `read_timeout` shorter than the sliding-sync long-poll would likely
  cut every idle poll, because the server sends nothing until it has
  data or the poll expires (inferred, untested).
- Tor circuits take seconds to build. Choose longer values for Tor
  accounts, and consider tuning `RequestConfig` per policy with
  `ClientBuilder::request_config` (builder L425), after testing.

## Redirects and authenticated media

- Authenticated media endpoints may answer 307/308 to another host such
  as a CDN
  ([spec v1.19, content repository](https://spec.matrix.org/v1.19/client-server-api/#content-repository)).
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
  media (`matrix-sdk/src/media.rs` L833–915). Enforcing authenticated
  media only needs your own `MediaFetcher` installed with
  `ClientBuilder::media_fetcher` (builder L201) or
  `Client::set_media_fetcher` (`client/mod.rs` L4477); no verified
  design exists here, including how its caches are keyed per account.
- Never pass a media URL to the UI toolkit or the OS: some toolkits
  fetch a URL image source themselves, outside the account's client.
  Fetch bytes through the account's `client.media()` and hand them over
  decoded.

## Dependencies and features

- The constructor's crate depends on `reqwest` 0.13 with the `socks`
  feature. It must resolve to the same `reqwest` as matrix-sdk, because
  `http_client` takes that crate's `reqwest::Client` type (matrix-sdk
  also re-exports it as `matrix_sdk::reqwest`, `matrix-sdk/src/lib.rs`
  L36).
- matrix-sdk's `socks` feature is `reqwest/socks`
  (`crates/matrix-sdk/Cargo.toml` `[features]`). Enabling it on either
  crate turns it on for both.
- matrix-sdk's default `rustls-aws-lc-rs` enables `reqwest/rustls`. Do
  not add a second TLS backend (`native-tls`); Cargo would unify both
  in. matrix-sdk 0.20.0 has no rustls dependency of its own, and reqwest
  and its TLS dependencies use rustls with `default-features = false`,
  so a plain graph lacks rustls's `prefer-post-quantum` feature. Up to
  rustls 0.23.47 that put X25519MLKEM768 last; since 0.23.48 it comes
  first whatever the features, and 0.23.49 also sends a P-384 key share
  (checked 2026-12-23). So the lockfile's rustls version decides what
  the ClientHello offers.
- reqwest 0.13.5 has no option for the key exchange order. To set it,
  build a `rustls::ClientConfig` and pass it to
  `ClientBuilder::tls_backend_preconfigured`. reqwest then ignores its
  own TLS options (`tls_version_min`, `tls_certs_only`), so the
  configuration must hold the verifier, the versions and ALPN itself,
  and its rustls must be the version reqwest resolves to.
- `Accept-Encoding` follows reqwest's decompression features: matrix-sdk
  0.20 enables `gzip`, and a crate that turns on `brotli`, `deflate` or
  `zstd` changes the header for every request. Assert the feature sets
  in CI with `cargo tree -e features -i reqwest` and `-i rustls`.
- Do not enable reqwest's `cookies` or `hickory-dns` features.

## Testing transport

Hermetic tests (no real network) worth having:

- **The Tor policy never connects directly.** A fake SOCKS5 server and a
  plain TCP listener standing in for a direct destination. Send requests
  to every URL shape the client uses (`https` and `http`, a DNS name,
  IPv4 and IPv6 literals, a `.onion` name, a non-default port, a
  redirect to another host, an `https` URL redirecting to `http`).
  Assert the plain listener receives nothing and the SOCKS server
  receives every connection, then stop the SOCKS server and assert that
  requests fail and the plain listener still sees nothing.
- **Domain names reach the proxy.** The fake SOCKS5 server asserts that
  each CONNECT uses address type 0x03 (domain name), never an IP literal
  resolved locally, for DNS destinations.
- **Per-account credentials.** Two accounts' clients present different
  username/password pairs; a request with unknown credentials is
  refused.
- **Headers.** Against `MatrixMockServer` (matrix-sdk feature `testing`,
  `matrix-sdk/src/test_utils/mocks/mod.rs` L198), with the `Client`
  built by the project's own constructor for a direct account pointed at
  `server.uri()`: every request carries the intended User-Agent and no
  `Referer`, the header set matches a golden value, no request body or
  header contains the client's own name, and a password login sends no
  `initial_device_display_name`. A ClientHello capture compared with a
  golden value catches TLS drift. `MockClientBuilder` would not test
  this, because it never calls the project's constructor. If the project
  refuses plain `http://` homeservers, admit the mock server's loopback
  URL through a test-only allowlist rather than weakening the rule.
- **Route decisions.** If the route decision lives in a pure or verified
  core, its own tests or proofs cover it; these tests only check that
  the constructor carries each answer out.
- **System proxy ignored.** With `HTTP_PROXY`/`ALL_PROXY` set in the
  test process to a listener, a direct client never connects to it.
- **Redirect.** A mock media endpoint answering 307 to a second host:
  the second request has no `Authorization` header and, for a Tor
  client, goes through the fake SOCKS server.
