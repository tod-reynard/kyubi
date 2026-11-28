# Research: tor-privacy (2026-11-28)

> Research record made on 2026-11-28 by a research agent, before the
> design docs were written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Tor routing and privacy hardening for kyubi (research as of 2026-11-28)

Evidence labels used below: **[V]** means I read the source, docs or
spec, or ran a check. **[I]** means inferred and not tested. Source
paths are upstream repo paths or URLs.

---

### 1. Three findings that block the design

**1.1 The toolchain is too old.** Rust 1.90 cannot build any current
version of the stack. [V]

- `matrix-sdk` 0.20.0 (2026-11-25) declares `rust-version = 1.96`. So do
  0.19.0 and 0.19.1.
- `arti-client` 0.48.0 (2026-11-04) declares 1.92.
- Current stable is 1.100.1, built 2026-11-25 (static.rust-lang.org
  channel manifest).
- Run `rustup update stable` and pin it in `rust-toolchain.toml`. Verus
  pins its own toolchain, so check that the two can coexist.

**1.2 arti-client 0.48 and matrix-sdk 0.20 cannot be in the same Cargo
graph.** [V] I tested this with `cargo generate-lockfile`.

- `tor-dirmgr` 0.48 requires `rusqlite >=0.36, <0.41`, which means
  libsqlite3-sys 0.38.
- `matrix-sdk-sqlite` 0.20 requires `rusqlite ^0.41.1`, which means
  libsqlite3-sys 0.39.
- Both libsqlite3-sys versions declare `links = "sqlite3"`, and Cargo
  refuses the graph.
- `matrix-sdk =0.19.1` (rusqlite 0.40.2) together with
  `arti-client =0.48.0` resolves (661 packages).
- I only resolved the graph. I did not compile it, because local rustc
  is 1.90.
- Arti main already widened the range to `>=0.36.0, <0.43.0`: MR !4678
  "Allow rusqlite 0.42.x", merged 2026-11-26. Arti has released roughly
  monthly (2026-09-02, 10-01, 11-04), so 0.49 will probably fix this in
  early December. That release timing is [I].

Workarounds, in order of preference:

1. **Run Tor in a helper process** (section 2.3). This avoids the
   conflict entirely.
2. Use matrix-sdk 0.19.1 until arti 0.49 ships.
3. Add a `[patch.crates-io]` git pin of arti main.

**1.3 Arti cannot be plugged into reqwest directly. Use SOCKS5h.** [V]

- matrix-sdk accepts only a `reqwest::Client`. The relevant API is
  `ClientBuilder::http_client(reqwest::Client)` in
  `crates/matrix-sdk/src/client/builder/mod.rs:497`. It is mutually
  exclusive with `.proxy()`, `.user_agent()` and the certificate
  options.
- `ClientBuilder::proxy()` is documented as "only HTTP proxies are
  supported".
- reqwest 0.13.5 `connector_layer` must return
  `reqwest::connect::sealed::Conn`. Its fields are `pub(super)`, so
  external code cannot wrap an arti `DataStream` in one
  (`src/connect.rs:1338-1353`).
- `unix_socket` is `#[cfg(unix)]` only and bypasses proxy logic.
- `arti-hyper` is dead. Arti 1.2.5 (2024-06-27) "Stop publishing the
  obsolete `arti-hyper` crate". The replacements are
  `examples/hyper-examples/src/bin/hyper-http-client-example.rs` (raw
  hyper over a `DataStream`) and `arti-ureq`. Neither helps with
  reqwest.
- What does work is reqwest's `socks` feature with
  `socks5h://user:pass@127.0.0.1:PORT`:
  - Scheme `socks5h` maps to `DnsResolve::Proxy` (`src/connect.rs:541`),
    so the hostname is sent to the proxy and nothing is resolved
    locally.
  - hyper-util 0.1.21 parses the URL userinfo into
    `Auth::Raw(user, pass)` (`src/client/proxy/matcher.rs:362-375`).
  - reqwest passes those credentials to `SocksV5::with_auth`
    (`src/connect.rs:1955-1960`).
- So SOCKS credentials can carry the per-account isolation key.
- Turn on matrix-sdk's `socks` feature (it forwards to `reqwest/socks`),
  or depend on reqwest with `socks` yourself.

---

### 2. Arti integration design

#### 2.1 Versions and stability [V]

- `arti-client` 0.48.0 and `arti` 2.8.0 were both released 2026-11-04.
  `tor-*` crates are 0.48.0 and `arti-rpc-client-core` is 0.48.0.
- The README says the API is "not all yet completely stable". It follows
  semver but expects breakage before 1.x. Lower-level crates are "even
  more unstable".
- Since Arti 2.0.0 (2026-02-02), every API in the `arti` crate except
  `main()` sits behind `experimental-api`. Do not embed
  `arti::run_proxy`.
- **Arti can call `exit(1)`** if the consensus says this version is
  obsolete. This can happen while running but not at startup.
  Issue #1932 ("Implement shutdown functionality") is still open
  (updated 2026-11-18). An in-process arti can therefore kill the GUI
  without warning. Ship arti updates promptly, and keep the SQLite
  stores crash-safe (WAL).
- The arti 2.8.0 changelog has many RUSTSEC fixes. Budget for monthly
  bumps.

#### 2.2 How the SOCKS bridge works

Write a small SOCKS5 server on top of `arti-client` instead of using the
`arti` binary crate.

1. Create one shared `TorClient<PreferredRuntime>`:
   - `TorClient::builder().config(cfg).bootstrap_behavior(BootstrapBehavior::OnDemand).create_unbootstrapped()`
   - `cfg = TorClientConfigBuilder::from_directories(state_dir, cache_dir)`

2. For each account, call `tor.isolated_client()`. The doc says the
   handles "share internal state and configuration, but their streams
   will never share circuits". [V]
   - For one-off destinations, set a fresh token in `StreamPrefs` with
     `new_isolation_group()` or `set_isolation(IsolationToken::new())`.
     Examples are client-side URL previews or a well-known lookup on a
     foreign domain.
   - Do not use `isolate_every_stream()`. Its docs warn about the
     performance cost and say it gives no extra privacy.

3. Listen on `127.0.0.1:0`.
   - Accept only SOCKS5, method 0x02 (username/password), command
     CONNECT.
   - Give each account a random 128-bit username and password. Compare
     them in constant time and reject unknown credentials. This stops
     other local processes from borrowing kyubi's circuits.
   - Map the credentials to that account's isolated `TorClient`. Call
     `connect_with_prefs((host, port), &prefs)`, then run
     `tokio::io::copy_bidirectional`.
   - `DataStream` implements the tokio traits when the `tokio` feature
     is on. Arti buffers writes, so flush them. [V]

4. Build one `reqwest::Client` per account:

   ```rust
   reqwest::Client::builder()
       .proxy(reqwest::Proxy::all(format!("socks5h://{u}:{p}@127.0.0.1:{port}"))?) // also disables system proxy (client.rs:1425)
       .user_agent("kyubi")
       .min_tls_version(reqwest::tls::Version::TLS_1_2)
       .build()?
   ```

   Pass it to `matrix_sdk::Client::builder().http_client(..)`.

5. Do not use `tor-socksproto` for parsing. It is a lower-level crate
   with the weakest stability. A hand-written parser for a fixed, tiny
   SOCKS5 subset is about 200 lines and has bounded inputs, which makes
   it a good **Verus target**. The property to prove: it reads no more
   than the declared lengths, and only the authorised (user, pass) to
   token map produces a connection.

Arti's own proxy follows the same pattern, which confirms the approach.
`crates/arti/src/proxy/socks.rs` builds a
`StreamIsolationKey(listener, ProvidedIsolation::LegacySocks(auth))`
from the SOCKS auth. It also implements the `<torS0X>` extended-auth
convention and an HTTP CONNECT listener with `Tor-Stream-Isolation`
headers (`proxy/http_connect.rs`). [V]

**Single choke point, checked** [V]. Every non-test reqwest use in
matrix-sdk 0.20 goes through the client you supply:

- OAuth uses
  `ReqwestClient::from(client.inner.http_client.inner.clone())`
  (`authentication/oauth/mod.rs:287`).
- QR login and the MSC4108/MSC4388 rendezvous use
  `client.inner.http_client` (`qrcode/login.rs:444`, `grant.rs:409`,
  `rendezvous_channel/mod.rs:78`).
- The bare `reqwest::Client::new()` calls are all inside `#[cfg(test)]`
  modules.

#### 2.3 Recommended: run Tor in a helper process

Ship `kyubi-tor`, a small binary that contains `arti-client` and the
SOCKS bridge. The GUI spawns it and reads its port through a pipe on
stdin/stdout. This:

- removes the libsqlite3-sys conflict, since there are two dependency
  graphs,
- contains arti's `exit(1)` and any panic: the GUI sees the bridge drop,
  marks Tor accounts offline, and restarts the helper,
- shrinks the GUI binary,
- lets the "external Tor" mode reuse the same code path.

The cost is a loopback port, which the per-account random credentials
already protect. reqwest cannot do SOCKS over a Windows named pipe.
Sharing one `TorClient` across accounts still works inside the helper.

#### 2.4 Onion homeservers [V for the API, I for end to end]

- Turn on the `onion-service-client` feature.
  `address_filter.allow_onion_addrs` defaults to true, and
  `StreamPrefs::connect_to_onion_services(BoolOrAuto::Explicit(true))`
  overrides it.
- Add the `vanguards` feature. The default mode is "lite"
  (`arti-example-config.toml [vanguards]`).
- With socks5h the `.onion` name reaches arti untouched.
- I did not test `http://….onion` homeserver URLs through matrix-sdk
  discovery and versions checks.
- Onion homeservers only federate with servers configured for it, which
  is a server-side issue.
- Refuse to fall back to clearnet for any account whose homeserver is a
  `.onion`.

#### 2.5 Isolation: what it gives and what it does not

- **Separate circuits and exits per account** [V]: each homeserver sees
  a different exit IP for each account, and the circuit sharing that
  would let an exit or relay link two accounts does not happen.
- **Guards are shared** [V that `isolated_client` shares internal state;
  I that this includes the guard set]. One `TorClient` uses one guard
  set for all accounts. The guard already sees your real IP, so separate
  guards would add no unlinkability against it. Giving each account its
  own `TorClient` and state directory would only spread you across more
  guards, which raises exposure. Use one shared guard set.
- **Timing correlation remains** [I]. Accounts that come online together
  on app start, or send receipts for the same event at the same moment,
  can be linked by colluding homeservers. Mitigations:
  - Add a random 0–30 s per-account delay before the first sync.
  - Send receipts and typing only for the account whose panel is
    focused.
  - Never fan an action out to several accounts at once.
- **Key sharing between your own accounts conflicts with unlinkability**
  [I]. If keys move over Matrix (to-device `m.forwarded_room_key` or key
  requests between A and B), both homeservers see the two accounts
  exchange to-device messages, which links them for good.
  - Share keys only **inside the process**: export from A's OlmMachine
    store and import into B's. matrix-sdk offers
    `Encryption::export_room_keys` / `import_room_keys` at the file
    level. A direct store-to-store import would need investigation.
  - Gate it behind a per-account-pair setting that defaults off when
    either account uses Tor.

#### 2.6 Bootstrap UX [V for the API]

- `TorClient::bootstrap_events()` yields `BootstrapStatus`. Use
  `as_frac()`, `ready_for_traffic()`, `blocked()` (which returns
  `Option<Blockage>`), and its `Display`.
- With `BootstrapBehavior::OnDemand`, matrix requests wait for bootstrap
  instead of failing.
- UI: a status-bar segment and a command-palette entry, "Tor: 43% –
  fetching microdescriptors", with per-account "waiting for Tor" states.
  Show `blocked()` text with a link to bridge settings.
- The first run downloads the consensus and microdescriptors. Later runs
  use the cache. [I]
- When all Tor accounts are paused, call
  `TorClient::set_dormant(DormantMode::…)`.
- For bridges and pluggable transports, use the `bridge-client` and
  `pt-client` features and `config::BridgesConfig`. Arti does **not**
  ship PT binaries such as lyrebird or snowflake, so you must bundle
  them or ask for a path.

#### 2.7 Storage, Windows, size

- Arti's default directories are `${ARTI_CACHE}` and
  `${ARTI_LOCAL_DATA}`, from
  `ProjectDirs::from("org","torproject","Arti")`. Override them with
  `from_directories` to `(source: kyubi data)/tor/state` and
  `(source: kyubi cache)/tor`. The cache directory can be shared; state
  holds the guard selection. [V]
- `fs-mistrust` 0.16.1: "On Windows, we accept all file permissions and
  owners". So arti does not check permissions there, and kyubi should
  set ACLs on its data directory itself. [V]
- Features (in-process or helper): `default-features = false`, plus
  `tokio`, `rustls`, `compression`, `onion-service-client`, `vanguards`,
  `static-sqlite`, and optionally `bridge-client` and `pt-client`.
  - `rustls` and `static*` are marked `__is_nonadditive`. `compression`
    needs a C compiler, which MSVC provides.
  - Arti 0.48 MSRV is 1.92.
- Size: arti's own measurement of the `arti` CLI (`release-small`,
  x86_64) is about 4.27 MB gzipped as of 2025-09-30. Source:
  `doc/dev/metrics/heap_and_download_size.md`, which I read via a
  mirror. The extra size in kyubi will be lower because tokio, rustls
  and SQLite are shared. [I]

#### 2.8 Other ways to route through Tor

| Mode | How | Notes |
|---|---|---|
| Embedded arti (default when Tor is on) | §2.2/2.3 | Best UX. |
| External Tor SOCKS | User gives `socks5h://host:port`: system tor 9050, Tor Browser 9150 | Required on Tails and Whonix, where direct connections are blocked and Tor over Tor must be avoided. C tor's SocksPort isolates by SOCKS auth by default [I, from tor(1)], so per-account credentials still isolate. Detect `TOR_SOCKS_HOST`/`PORT`. |
| Arti RPC | `arti-rpc-client-core` 0.48 to an external arti. RPC was declared stable in 1.4.2 (2025-03-31). Methods include `arti:get_client_status`, `arti:watch_client_status`, `arti:new_isolated_client` | Gives bootstrap status and RPC-object-scoped isolation against a user-run arti. Optional, later. |
| System or HTTP proxy | `reqwest::Proxy::all(url)` | Not anonymity. Label it "proxy", not "Tor". |
| Direct | reqwest **with `.no_proxy()`** | By default reqwest adds `ProxyMatcher::system()` (env vars, plus OS settings if `system-proxy` is enabled) unless you set an explicit proxy or `no_proxy()` (`async_impl/client.rs:417`). matrix-sdk's own `HttpSettings::make_client` never calls `no_proxy()`. Decide this explicitly. |

---

### 3. Fail-closed network policy

- **One constructor.** Only
  `net::make_http_client(account, NetworkPolicy)` may build a
  `reqwest::Client`. Enforce it with clippy `disallowed-methods` on
  `reqwest::Client::new`, `reqwest::Client::builder` and `reqwest::get`
  everywhere else.
  - The invariant to prove (Verus or a test): if the policy is Tor, the
    client has exactly one `Proxy::all(socks5h://…)` and nothing else.
  - If the bridge is down, reqwest errors. It never falls back to a
    direct connection.
- **DNS** [V]. With `socks5h`, reqwest never resolves names. Arti
  reaches relays by IP. Ban `ToSocketAddrs`, `hickory`, and
  `getaddrinfo` in Tor paths.
- **GPUI** [V, zed main]. `ImageSource::from(&str or String)` treats any
  parseable URL as `Resource::Uri`. `ImageAssetLoader` fetches it with
  `cx.http_client()`, which defaults to `NullHttpClient`.
  - Never call `App::set_http_client`.
  - Hand images to GPUI only as `ImageSource::Image(Arc<Image>)` or
    `Render(Arc<RenderImage>)`, built from bytes fetched through the
    account's client.
- **OAuth / next-gen auth.** The system browser opens the authorization
  URL outside Tor. [I] For Tor accounts:
  - Prefer QR login. matrix-sdk 0.20 has `OAuth::login_with_qr_code` and
    `grant_login_with_qr_code` (feature `qrcode`).
  - Or show the URL with "open in Tor Browser" / copy.
  - Keep password login.
- **Calls** (MatrixRTC, LiveKit, TURN) are UDP/WebRTC and cannot go over
  Tor. Disable them for Tor accounts. [I]
- **Redirects.** Authenticated media may redirect with 307/308 to a CDN
  (spec v1.19). reqwest strips `Authorization` and `Cookie` on
  cross-host redirects (`redirect.rs:239`), and `Proxy::all` covers the
  CDN host too. [V]

---

### 4. Matrix-specific leaks and defaults

| Vector | What others do | kyubi default |
|---|---|---|
| **Device display name** | Spec v1.19: "The display names of devices are publicly visible. Clients should consider advising the user of this." [V] Element Web sends `"%(appName)s: %(browserName)s on %(osName)s"`, where appName is the host plus path. Element Desktop sends `"%(brand)s Desktop: %(platformName)s"`. Element X Android password login sends `"Element X Android"`. Fractal sends `APP_NAME` ("Fractal" in a 2022 commit; current source calls `.initial_device_display_name(APP_NAME)`). Nheko sends `"Nheko on Windows"` and similar. [V] Synapse has hidden device names over federation since 1.59 (`allow_device_name_lookup_over_federation=false`), but local users can still see them. [snippet] | Send `initial_device_display_name = "kyubi"` with no OS, hostname or account label. Offer rename with the spec's warning. Dehydrated devices default to "Dehydrated device" [V]; pass "kyubi". |
| **User-Agent** | matrix-sdk default is `"matrix-rust-sdk"` (`http_client/native.rs:242`). Element X Android sends `Element X/1.5.0 (Xiaomi Mi 9T; Android 11; …; Sdk <sha>)`. Element X iOS sends device model, OS version and screen scale. [V] OAuth servers such as MAS probably label sessions from the UA. [I] | Send `kyubi`: no version, no OS. Every kyubi user over Tor then shares one UA. Send no Accept-Language. reqwest adds none by default [I]. |
| **URL previews** | Spec: "Clients should consider avoiding this endpoint for URLs posted in encrypted rooms." [V] matrix-sdk uses `/_matrix/client/v1/media/preview_url` when the server supports it (`media.rs:677`). | Off everywhere. Never use them in E2EE rooms. Optionally render MSC4095 bundled `m.url_previews` (merged into the proposals repo) on receipt, with images fetched through your own homeserver. Client-side fetch is opt-in, over Tor, with a fresh isolation token per destination. |
| **Media and avatars** | Authenticated media arrived in v1.11, with a freeze in v1.12. matrix-sdk uses the v1 endpoints when the server advertises them (`media.rs:843-909`). [V] | Use authenticated endpoints only, never `?access_token=`. The homeserver fetches remote media, so remote servers see your homeserver, not you. Cache per account (§5). |
| **Read receipts** | `m.read.private` since v1.4: "Servers MUST NOT send" it to others. [V] API: `Room::send_single_receipt`, `send_multiple_receipts`. [V] | Private receipts by default; public is opt-in per scope (account, space or room). |
| **Typing** | `Room::typing_notice(bool)` [V] | Off by default. |
| **Presence** | Spec: published to everyone in shared rooms, which includes federation for public rooms. [V] matrix-sdk's sync presence defaults to **Online**. `Client::set_presence(PresenceState, Option<String>, immediate)` sets it, and sliding sync uses `client.sync_presence()` (`sliding_sync/mod.rs:570`). [V] | Call `set_presence(PresenceState::Offline, None, false)` before the first sync. Presence is opt-in. |
| **Timezone** | `m.tz` profile field, added in v1.16. [V] | Never publish it unless the user explicitly asks. |
| **Identity server / 3PID** | `.well-known` may advertise `m.identity_server`. [V] Lookups hash 3PIDs with a pepper [I, identity spec not re-read]. | Never contact one by default and ignore the advertisement. No contact upload. 3PID binding is opt-in with a terms prompt. |
| **Push** | Pusher fields include `device_display_name`, `lang`, `profile_tag`, the gateway `url`, and `format: event_id_only`. [V] | Desktop gets notifications from sync, so register no pusher. If UnifiedPush comes later: `event_id_only`, a generic name, no `lang`. |
| **Analytics / crash** | Element offers opt-in PostHog and Sentry/rageshake. [I] | None. Crash dumps stay local and are exported manually after scrubbing tokens and IDs. Logs redact MXIDs and room IDs by default. Arti already uses `safelog`. |
| **Integration managers / widgets** | They load third-party origins. [I] | Off. |
| **OS notifications** | Windows keeps toast history in a per-user database. [I] | Default notification body is "New message" with no sender or content for E2EE rooms. Configurable by scope. |

---

### 5. Per-account isolation

For each account, keep separate:

- the `reqwest::Client`, so connection pools, cookies (reqwest `cookies`
  stays off) and TLS session caches are not shared,
- SOCKS credentials, giving an isolated `TorClient`,
- the matrix-sdk store directory
  (`sqlite_store_with_config_and_cache_path(config, Some(cache))`),
- the store key and session tokens in the keyring,
- the media cache and in-memory image cache, keyed by (account, mxc),
- the log file and the tracing span field.

matrix-sdk does not persist the access or refresh token for you. Store
the `MatrixSession` in the keyring, as Fractal's `Secret::store_session`
does. Never share a GPUI image cache entry across accounts.

---

### 6. Local protection at rest

**SQLite stores** [V]:

- `matrix-sdk-sqlite` uses `matrix-sdk-store-encryption::StoreCipher`.
  Values are encrypted with XChaCha20-Poly1305 and keys are hashed with
  blake3, keyed per table. This covers the state, crypto, event-cache
  and **media** stores (`media_store.rs:164`).
- It encrypts values only. The SQLite file layout is not encrypted,
  unlike SQLCipher-style page encryption, so schema, row counts and
  value sizes are visible. [I]
- Use `SqliteStoreConfig::new(path).key(Some(&key32))`, which runs no
  derivation. The doc says `passphrase()` "runs an expensive derivation…
  on every open". `high_entropy_passphrase()` migrates stores created
  with a base64 random passphrase.
- `ClientBuilder::sqlite_store(path, Option<&str>)` goes through
  `passphrase()`, so use `sqlite_store_with_config_and_cache_path`
  instead.
- Encrypt kyubi's own files (config cache, attachments saved for offline
  use, the search index) with the same per-account key, using
  XChaCha20-Poly1305 through `chacha20poly1305`.
- Plain-text config files (JSONC, YAML, TOML) must not contain tokens,
  and should not contain MXIDs if the user opts for a "private" profile.

**Keyring** [V]:

- `keyring` 4.2.0 (2026-08-29) is now a sample and compatibility
  wrapper. Its README tells applications to depend on `keyring-core`
  1.1.0 (2026-11-20) plus specific stores:
  - `windows-native-keyring-store` 1.1.0 (Credential Manager)
  - `apple-native-keyring-store` 1.0.3 (Keychain)
  - `zbus-secret-service-keyring-store` or
    `dbus-secret-service-keyring-store` 1.0.1 (Secret Service)
  - `linux-keyutils-keyring-store` 1.0.0 (kernel keyring, which does not
    persist across reboot)
- The API: `keyring_core::set_default_store(Arc<CredentialStore>)`,
  `Entry::new(service, user)`, `set_secret` / `get_secret` /
  `delete_credential`.
- Store one random 32-byte key per account and the serialized session.
  Use opaque `user` names such as `acct-<uuid>`, not MXIDs, because
  credential managers show them.
- Fall back to an Argon2id passphrase when no Secret Service is
  available (headless Linux, Tails).
- The OS keyring protects against other users and offline disk theft,
  not against malware running as the same user. [I]

**Secrets in memory:**

- `zeroize` 1.9.2 (2026-11-17) [V]; matrix-sdk already depends on it.
- `secrecy` 0.10.3 (last release 2024-10-09) [V] provides `SecretBox` /
  `SecretString`.
- Treat both as hygiene. reqwest `HeaderValue`s, serde copies, and GPUI
  text-input buffers holding passwords or recovery keys are not
  zeroized. [I]
- Disable core dumps (Linux `prctl(PR_SET_DUMPABLE,0)`) and keep WER
  full dumps off on Windows. [I]

**Screenshots:**

- Windows: `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`. [I
  for the API details]
- macOS: Apple's docs call `NSWindow.SharingType.none` "a legacy
  constant that macOS no longer uses". ScreenCaptureKit on 15+ ignores
  it, and Apple DTS says there is no public API. [snippet]
- Linux/Wayland: none.
- Ship it as an opt-in "hide from screen capture" setting (on in a
  "private" profile) and tell users it is best effort.

**Clipboard** [snippet, Microsoft Learn]:

- When copying secrets such as recovery keys, or optionally all E2EE
  message text, also set the registered formats
  `ExcludeClipboardContentFromMonitorProcessing`,
  `CanIncludeInClipboardHistory`=0 and `CanUploadToCloudClipboard`=0.
- On macOS, use the `org.nspasteboard.ConcealedType` convention. On KDE,
  `x-kde-passwordManagerHint=secret`. [I]
- Clear the clipboard after 30–60 s.

---

### 7. Defaults summary

| Setting | Default |
|---|---|
| Tor | Off globally. Offered at onboarding. Per-account scope, plus a global "Tor for all" kill-switch. An account that enables Tor never runs without it. |
| Tor engine | Embedded arti in a `kyubi-tor` helper. External SOCKS as an option. Auto-detect Tails/Whonix. |
| Isolation | One `isolated_client` per account. Fresh token per foreign destination. |
| Non-Tor proxy | Explicit `no_proxy()` unless the user picks "system proxy". |
| Device name / UA | `kyubi` / `kyubi` |
| Receipts / typing / presence | Private / off / offline |
| URL previews | Off. Bundled previews from others are rendered without fetching from third parties. |
| Identity server, integrations, analytics, pushers | None |
| Store encryption | Always on. Random key in the OS keyring, passphrase fallback. |
| Notifications | No content for E2EE rooms |
| Screen-capture exclusion | Off (on in the "private" profile) |
| Cross-account key sharing | In-process only. Off when either account uses Tor. |

### 8. Pitfalls checklist

- MSRV is 1.96 and the sqlite `links` conflict exists (§1).
- `http_client()` makes matrix-sdk ignore `user_agent` and `proxy`, so
  set the UA on the reqwest builder.
- With a custom client, check how the SDK's `RequestConfig` timeouts
  apply. `HttpSettings::apply_timeouts` only runs for clients the SDK
  builds itself.
- `socks5` without the `h` leaks DNS.
- A GPUI `img("https://…")` call silently attempts a fetch. It fails
  closed only while `NullHttpClient` is in place.
- Arti `exit(1)`.
- PT binaries are not bundled.
- `fs-mistrust` does nothing on Windows.
- The OAuth browser hop goes outside Tor.
- Simultaneous actions across accounts can link them.

## Key facts

- arti-client 0.48.0 released 2026-11-04, rust-version 1.92; arti 2.8.0
  same day (read-source-or-docs)
  <https://crates.io/api/v1/crates/arti-client>
- matrix-sdk 0.20.0 released 2026-11-25 with rust-version 1.96 (0.19.x
  also 1.96); local Rust 1.90 is too old; current stable is 1.100.1
  (read-source-or-docs)
  <https://crates.io/api/v1/crates/matrix-sdk/versions>
- arti-client 0.48 + matrix-sdk 0.20 fail to resolve: tor-dirmgr needs
  rusqlite <0.41 (libsqlite3-sys 0.38), matrix-sdk-sqlite 0.20 needs
  rusqlite ^0.41.1 (libsqlite3-sys 0.39), and both link sqlite3.
  matrix-sdk 0.19.1 resolves with arti 0.48 (lockfile only, not
  compiled) (read-source-or-docs)
  <https://crates.io/api/v1/crates/tor-dirmgr/0.48.0/dependencies>
- Arti main widened rusqlite to >=0.36.0,<0.43.0 (MR !4678 merged
  2026-11-26); that the next release ships it is inferred
  (read-source-or-docs)
  <https://gitlab.torproject.org/tpo/core/arti/-/merge_requests/4678>
- matrix-sdk ClientBuilder::http_client(reqwest::Client) is the only
  custom transport hook; it ignores proxy/user_agent/cert settings;
  ClientBuilder::proxy supports only HTTP proxies (read-source-or-docs)
  <https://docs.rs/crate/matrix-sdk/0.20.0/source/src/client/builder/mod.rs>
- reqwest 0.13.5 connector_layer must return the sealed Conn type
  (pub(super) fields), so an arti DataStream cannot be injected; socks5h
  uses proxy-side DNS; URL userinfo becomes SOCKS5 username/password
  auth (read-source-or-docs)
  <https://docs.rs/crate/reqwest/0.13.5/source/src/connect.rs>
- reqwest automatically adds the system/env proxy matcher unless
  .proxy() or .no_proxy() is called; matrix-sdk's default HttpSettings
  does neither and defaults the UA to 'matrix-rust-sdk'
  (read-source-or-docs)
  <https://docs.rs/crate/matrix-sdk/0.20.0/source/src/http_client/native.rs>
- All non-test matrix-sdk 0.20 HTTP traffic (OAuth via oauth2-reqwest,
  QR login/rendezvous) uses the Client's own reqwest::Client
  (read-source-or-docs)
  <https://docs.rs/crate/matrix-sdk/0.20.0/source/src/authentication/oauth/mod.rs>
- arti-hyper stopped being published in Arti 1.2.5 (2024-06-27);
  replacements are examples/hyper-examples and arti-ureq
  (read-source-or-docs)
  <https://gitlab.torproject.org/tpo/core/arti/-/blob/main/CHANGELOG.md>
- Since Arti 2.0.0 all `arti` crate APIs except main() are
  experimental-api only (read-source-or-docs)
  <https://gitlab.torproject.org/tpo/core/arti/-/blob/main/CHANGELOG.md>
- arti-client can call exit(1) on an 'obsolete' consensus while running;
  issue #1932 is still open (read-source-or-docs)
  <https://gitlab.torproject.org/tpo/core/arti/-/issues/1932>
- TorClient::isolated_client() returns handles whose streams never share
  circuits but which share internal state; StreamPrefs has
  new_isolation_group, set_isolation, isolate_every_stream,
  connect_to_onion_services(BoolOrAuto) (read-source-or-docs)
  <https://docs.rs/crate/arti-client/0.48.0/source/src/client.rs>
- Arti's SOCKS proxy isolates by (listener, client IP) plus SOCKS auth,
  and supports <torS0X> extended auth and an HTTP CONNECT listener with
  Tor-Stream-Isolation headers (read-source-or-docs)
  <https://gitlab.torproject.org/tpo/core/arti/-/blob/main/crates/arti/src/proxy/socks.rs>
- Arti default dirs come from ProjectDirs(org, torproject, Arti) and are
  overridable via TorClientConfigBuilder::from_directories; fs-mistrust
  accepts all permissions on Windows (read-source-or-docs)
  <https://docs.rs/crate/fs-mistrust/0.16.1/source/README.md>
- Arti onion client needs the onion-service-client feature;
  allow_onion_addrs defaults true; vanguards default mode is lite
  (read-source-or-docs)
  <https://gitlab.torproject.org/tpo/core/arti/-/blob/main/crates/arti/src/arti-example-config.toml>
- arti CLI release-small build is about 4.27 MB gzipped (2025-09-30
  measurement) (search-snippet-only)
  <https://gitlab.torproject.org/tpo/core/arti/-/blob/main/doc/dev/metrics/heap_and_download_size.md>
- Matrix spec v1.19: 'The display names of devices are publicly visible.
  Clients should consider advising the user of this.'
  (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/#device-management>
- m.read.private added in v1.4 and servers MUST NOT send it to others;
  /preview_url guidance says to avoid it for encrypted rooms;
  authenticated media is v1.11; m.tz profile field is v1.16;
  set_presence=offline is supported on /sync (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/>
- Element Web device name is '%(appName)s: %(browserName)s on
  %(osName)s'; Element Desktop is '%(brand)s Desktop: %(platformName)s'
  (read-source-or-docs)
  <https://github.com/element-hq/element-web/blob/develop/apps/web/src/vector/platform/WebPlatform.ts>
- Element X Android password login uses initialDeviceName 'Element X
  Android'; its UA includes manufacturer, model, Android version, build
  ID and SDK SHA (read-source-or-docs)
  <https://github.com/element-hq/element-x-android/blob/develop/libraries/network/src/main/kotlin/io/element/android/libraries/network/useragent/DefaultUserAgentProvider.kt>
- Nheko default device names are 'Nheko on <OS>'; Fractal uses
  initial_device_display_name(APP_NAME) (read-source-or-docs)
  <https://github.com/Nheko-Reborn/nheko/blob/master/src/LoginPage.h>
- Synapse hides device names over federation by default since v1.59
  (allow_device_name_lookup_over_federation) (search-snippet-only)
  <https://github.com/matrix-org/synapse/pull/12616>
- matrix-sdk sync presence defaults to Online;
  Client::set_presence(PresenceState, Option<String>, immediate) changes
  the default used by sync and sliding sync (read-source-or-docs)
  <https://docs.rs/crate/matrix-sdk/0.20.0/source/src/client/mod.rs>
- matrix-sdk-sqlite encrypts values (XChaCha20-Poly1305) and hashes keys
  (keyed blake3) through StoreCipher for the state, crypto, event-cache
  and media stores; SqliteStoreConfig::key() skips the KDF while
  passphrase() runs an expensive KDF on each open (read-source-or-docs)
  <https://docs.rs/crate/matrix-sdk-sqlite/0.20.0/source/src/lib.rs>
- keyring 4.2.0 is a wrapper; apps should use keyring-core 1.1.0 plus
  store crates (windows-native 1.1.0, apple-native 1.0.3, zbus/dbus
  secret-service 1.0.1, linux-keyutils 1.0.0) (read-source-or-docs)
  <https://docs.rs/crate/keyring/4.2.0/source/README.md>
- GPUI ImageSource from a URL string is fetched with cx.http_client(),
  which defaults to NullHttpClient (read-source-or-docs)
  <https://github.com/zed-industries/zed/blob/main/crates/gpui/src/elements/img.rs>
- macOS NSWindow sharingType .none is ignored by ScreenCaptureKit on
  macOS 15+; Apple calls it a legacy constant (search-snippet-only)
  <https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none>
- The Windows clipboard formats
  ExcludeClipboardContentFromMonitorProcessing,
  CanIncludeInClipboardHistory=0 and CanUploadToCloudClipboard=0 keep
  content out of history and cloud sync (search-snippet-only)
  <https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats>
- zeroize 1.9.2 (2026-11-17); secrecy 0.10.3 (2024-10-09); reqwest
  0.13.5; hyper 1.13.0; hyper-util 0.1.21 (read-source-or-docs)
  <https://crates.io/api/v1/crates/zeroize>

## Open questions

- Does arti 0.49 (expected early December 2026) ship the rusqlite <0.43
  range, so in-process arti works with matrix-sdk 0.20? Re-run cargo
  generate-lockfile after release.
- The arti-client + matrix-sdk 0.19.1 graph was only resolved, not
  compiled, because local rustc is 1.90. A compile check is needed on
  rustc 1.96 or later (Windows MSVC, with aws-lc-rs build requirements).
- When a custom reqwest::Client goes through http_client(), do
  matrix-sdk RequestConfig timeouts apply per request, or must they be
  set on the reqwest builder?
- Does matrix-sdk discovery and login work end to end with
  http://<name>.onion homeserver URLs over socks5h? Not tested.
- Do separate isolated_client handles share guards, as inferred? Confirm
  in tor-circmgr/tor-guardmgr source.
- Is there a supported store-to-store room-key import between two local
  matrix-sdk Clients that avoids file export, so own-account key sharing
  never touches the network?
- How does MAS name sessions for OAuth logins (client_name vs User-Agent
  parsing)? This determines whether a generic UA is enough to keep OS
  details out of session lists.
- Can GPUI expose the native window handle on Windows
  (raw-window-handle) for SetWindowDisplayAffinity, and what does it do
  on Wayland and X11?
- Which pluggable-transport binaries (lyrebird/obfs4, snowflake) can be
  bundled per platform, and under what licenses?
- Can the Verus toolchain pin coexist with the Rust 1.96+ toolchain that
  matrix-sdk needs?
