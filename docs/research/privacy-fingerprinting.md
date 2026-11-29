# Research: privacy, fingerprinting (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Summary

Status labels: **verified** means I read it in upstream source, the
spec, official docs, or a controlled capture. **Inferred** means I
reasoned it out and did not observe it. Synapse and MAS were read from
`develop`/`main` on 2026-11-28, not from release tags. Nothing was
installed, built or run, apart from fetching source files and taking
local sha256 hashes to compute JA4 values.

The most important finding is an IP leak of exactly the kind the owner
asked about. It comes first.

### IP leak: OAuth `logo_uri` is fetched by the system browser, outside Tor

- **What happens (verified).** MAS's consent template renders
  `(source: img class="consent-client-icon image" referrerpolicy="no-referrer" src="{{ client.logo_uri }}" /)`
  ([templates/pages/consent.html, MAS main](https://github.com/element-hq/matrix-authentication-service/blob/main/templates/pages/consent.html)).
- **Where the logo must live (verified).** MAS's registration policy
  requires `logo_uri` to be https and on the host of `client_uri` or a
  subdomain of it
  ([policies/client_registration/client_registration.rego](https://github.com/element-hq/matrix-authentication-service/blob/main/policies/client_registration/client_registration.rego)).
- **Consequence.** If kyubi registers a `logo_uri`, every OAuth login
  makes the user's browser fetch an image from kyubi's project host.
  That browser runs outside Tor. The project host (GitHub Pages,
  Codeberg or similar) then sees the user's real IP address, a
  timestamp, and the browser's User-Agent at login time.
- **Rule.** `ClientMetadata` never sets `logo_uri`.
- **The other fields.** `tos_uri` and `policy_uri` are only links,
  fetched if the user clicks one. `client_uri` is shown as text
  ("simplify_url"). Leave out `tos_uri` and `policy_uri` unless there is
  a real document; they must also be on the `client_uri` host.
  matrix-sdk's `ClientMetadata::new` sets all three optional fields to
  `None`
  ([registration.rs, matrix-sdk-0.20.0](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/authentication/oauth/registration.rs)).

## 1. HTTP headers on the wire

### reqwest 0.13.5 defaults (verified)

- `ClientBuilder::new()` inserts exactly one default header,
  `Accept: */*` (`src/async_impl/client.rs` L284-285 in
  [reqwest 0.13.5](https://docs.rs/crate/reqwest/0.13.5/source/src/async_impl/client.rs)).
- There is no default User-Agent. `.user_agent()` inserts one
  (L1134-1141).
- There is no Accept-Language and no Cookie (the `cookies` feature is
  off).
- `Referer` is sent only on redirects, and kyubi disables it.
- **Accept-Encoding depends on which features are compiled in.**
  - Each decompression flag defaults to `true` when its feature is
    compiled (`Accepts::default`, L124-137).
  - tower-http's `Decompression` layer inserts the header only if the
    request has none (`decompression/service.rs` L116).
  - The header values come from a fixed table in
    [tower-http 0.6.11 `compression_utils.rs`](https://docs.rs/crate/tower-http/0.6.11/source/src/compression_utils.rs)
    L27-46:
    - gzip only: `gzip`
    - gzip and br: `gzip,br`
    - gzip, deflate and br: `gzip,deflate,br`
    - all four: `zstd,gzip,deflate,br`
  - reqwest's docs add that it is also skipped when a `Range` header is
    present.
- **Feature unification fixes kyubi's value.** matrix-sdk 0.20 enables
  `reqwest` features `stream`, `gzip`, `http2` and `rustls-no-provider`
  on non-wasm targets
  ([Cargo.toml L185](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/Cargo.toml)).
  kyubi's own reqwest client therefore sends `accept-encoding: gzip`,
  unless some other crate in the graph turns on `brotli`, `zstd` or
  `deflate` and silently changes the value.
- **A controlled capture agrees.** Thumbprint's controlled capture of
  bare reqwest 0.13.5 with rustls shows `ja4h_r: ge20nn010000_accept__`,
  so the only default header was `accept`
  ([catalog #1112](https://thumbprint.me/catalog/1112)).
- **Connection headers (inferred).** hyper writes no
  `Connection: keep-alive` of its own on HTTP/1.1. HTTP/2 forbids
  connection-specific headers. I did not read hyper's h1 encoder in
  full.

### What matrix-sdk 0.20 adds (verified)

- **User-Agent** `matrix-rust-sdk`, but only when the SDK builds the
  client itself (`http_client/native.rs` L242). With
  `ClientBuilder::http_client(..)`, kyubi's reqwest builder decides.
- **`Authorization: Bearer <token>`**, from ruma's auth scheme
  (`ruma-common/src/api/auth_scheme.rs` L244,
  [ruma-0.18.0](https://github.com/ruma/ruma/blob/ruma-0.18.0/crates/ruma-common/src/api/auth_scheme.rs)).
- **`Content-Type`**: unset for GET, `application/json` for other
  methods, and `application/octet-stream` (or the file's type) for raw
  bodies (ruma `api.rs` doc, L28-30).
- **`Content-Length`** on streamed uploads (`native.rs` L312).
- Nothing else. `native.rs` only reads response headers.

**Header order (inferred).** reqwest merges client defaults into vacant
request entries, so request-specific headers come first, then `accept`
and `user-agent`, then `accept-encoding` from tower-http. Every
matrix-sdk-on-reqwest client produces the same order. Only the
homeserver sees headers. A Tor exit or network observer does not.

## 2. HTTP/2 negotiation and SETTINGS (verified)

- **ALPN.** With the `http2` feature, reqwest offers
  `["h2", "http/1.1"]` (`client.rs` L838-842).
- **hyper 1.11.0 client defaults** (`src/proto/h2/client.rs` L48-52,
  L106-115):
  - connection window 5 MB;
  - stream window 2 MB;
  - max frame size 16 KB;
  - max header list size 16 KB;
  - `enable_push(false)`;
  - no header-table size and no max-concurrent-streams setting.
- **Encoding order in h2 0.4.17.** SETTINGS are encoded in a fixed order
  (`frame/settings.rs` L229-257). Pseudo-headers go in the order
  `:method, :scheme, :authority, :path` (`frame/headers.rs` L720-741).
- **Akamai fingerprint.** Thumbprint measured
  `2:0;4:2097152;5:16384;6:16384|5177345|0|m,s,a,p` for reqwest 0.13.5,
  0.12.28 and 0.11.27 alike, and for both rustls and native-tls
  ([#1112](https://thumbprint.me/catalog/1112),
  [#1111](https://thumbprint.me/catalog/1111),
  [#1114](https://thumbprint.me/catalog/1114)).
- **Meaning.** This is the generic hyper fingerprint. Every Rust hyper
  client shares it, and it is unlike any browser (Chrome is `m,a,s,p`).
  Nothing kyubi can configure changes the population it belongs to, so
  the reqwest `http2_*` knobs should stay at their defaults.

## 3. TLS ClientHello: rustls 0.23.46 (verified from source and capture)

matrix-sdk 0.20's lockfile pins rustls 0.23.46, aws-lc-rs 1.18.1,
hyper-rustls 0.27.9 and rustls-platform-verifier 0.7.1.

### Common to both crypto providers

**Cipher suites** (`crypto/aws_lc_rs/mod.rs` L102-121; ring
`ALL_CIPHER_SUITES`):

- `1302, 1301, 1303` (TLS 1.3);
- `c02c, c02b, cca9, c030, c02f, cca8` (TLS 1.2);
- `TLS_EMPTY_RENEGOTIATION_INFO_SCSV` (`00ff`), added when TLS 1.2 is
  offered (`client/hs.rs` L390-393).

**Extensions on a cold connection:**

- server_name, supported_groups, ec_point_formats, signature_algorithms;
- status_request (always, `build_ocsp()`), extended_master_secret, ALPN;
- supported_versions, key_share, psk_key_exchange_modes (psk_dhe only);
- session_ticket (request).

**What is absent:**

- GREASE (only an optional ECH-GREASE mode exists);
- certificate compression (it needs the `brotli` or `zlib` features);
- SCT, record_size_limit and ALPS.

**Extension order is randomized** through `order_seed`
(`msgs/handshake.rs` L1063-1093). JA3 therefore varies between
handshakes, while JA4, which sorts extensions, stays stable. Whether the
seed is chosen per connection or per config is inferred; I did not trace
it.

**The platform verifier does not change the fingerprint.**
rustls-platform-verifier 0.7.1 returns the provider's
`supported_schemes()` on Windows, macOS, Android and other platforms.
signature_algorithms is therefore identical across operating systems,
and the OS is not leaked through it.

### aws-lc-rs provider (matrix-sdk's and reqwest's default)

- **Signature algorithms:**
  `0503, 0403, 0603, 0807, 0806, 0805, 0804, 0601, 0501, 0401, 0904, 0905, 0906`.
  The last three are ML-DSA-44, -65 and -87.
- **Supported groups without `prefer-post-quantum`:**
  `X25519, secp256r1, secp384r1, X25519MLKEM768`. Post-quantum comes
  last, and only an X25519 key share is sent (`initial_key_share` takes
  the first group).
- **The `prefer-post-quantum` feature is part of rustls's `default`
  features.** reqwest, hyper-rustls, tokio-rustls,
  rustls-platform-verifier and matrix-sdk all depend on rustls with
  `default-features = false`, so a plain matrix-sdk graph does not get
  it. Any crate in kyubi's graph that depends on rustls with default
  features flips it on silently.
- **JA4:** `t13d1011h2_61a7ad8aa9b6_0d308c48d2a3`. I computed it from
  source, and Thumbprint's controlled capture of reqwest 0.13.5 with
  rustls 0.23.46 shows the same value, with groups
  `001d,0017,0018,11ec`.
  - That capture negotiated `11ec`. An HRR to the post-quantum group is
    the likely mechanism, but that is inferred.
  - On resumption, pre_shared_key is added, which gives
    `t13d1012h2_61a7ad8aa9b6_7da7d362f1e1` (computed, not observed).

### ring provider

- Signature algorithms are the same list without P-521 and without
  ML-DSA (9 values).
- Groups are `X25519, secp256r1, secp384r1`, with no post-quantum
  option.
- JA4 is `t13d1011h2_61a7ad8aa9b6_3fcd1a44f3e3`. I computed it, and it
  matches Thumbprint's controlled capture of reqwest 0.12.28 with rustls
  0.23.42 and ring.

### Is the ClientHello distinctive? Public data

- rustls's ClientHello is small and unlike any browser: 10 suites
  against 15-20, and 11 extensions against 16-17. Fingerprinting sites
  flag it as a library client (scrappey; snippet only).
- **Who shares the aws-lc-rs fingerprint** (search snippets only):
  - GitHub PRs list `t13d1011h2_61a7ad8aa9b6_0d308c48d2a3` for plain
    reqwest.
  - They also list it for OpenAI's Codex CLI, which leads its key shares
    with X25519MLKEM768, so it shares the JA4 but not the group order.
- **Who shares the ring fingerprint:** the `..._3fcd1a44f3e3` value
  co-occurred 21,187 times in one Thumbprint view, and Tigris logged it
  from AI scrapers (snippet only).
- **Conclusion (inferred).** To a Tor exit or network observer, kyubi
  looks like "some Rust reqwest client" in a large, mostly non-Matrix
  population. JA4 omits the group list, so the post-quantum ordering is
  visible only to JA3-style or raw analyses.
- **Version drift.** JA4_c changes as rustls adds signature schemes
  (ML-DSA is new), so the population is really "reqwest plus recent
  rustls 0.23.x with aws-lc-rs". FoxIO's JA4 README warns that
  fingerprints change about yearly.

### Other matrix-rust-sdk clients

| Client | User-Agent | TLS stack | Initial device name | Status |
|---|---|---|---|---|
| Element X Android | `Element X/<ver> (<manufacturer> <model>; Android <rel>; (source: build id); Sdk <sha>)` ([DefaultUserAgentProvider.kt, develop](https://github.com/element-hq/element-x-android/blob/develop/libraries/network/src/main/kotlin/io/element/android/libraries/network/useragent/DefaultUserAgentProvider.kt)) | FFI default features include `rustls-aws-lc-rs`. The SDK's xtask builds with defaults plus `sentry` (swift.rs `FFI_FEATURES`; kotlin.rs features). That the shipped apps use exactly these builds is inferred | `"Element X Android"` (earlier research) | UA verified |
| Element X iOS | `<name>/<ver> (<device>; iOS (source: x.y.z); Scale/<s>)` ([UserAgentBuilder.swift](https://github.com/element-hq/element-x-ios/blob/develop/ElementX/Sources/Other/UserAgentBuilder.swift)) | as above | | UA verified |
| iamb | `iamb` | rustls aws-lc-rs (matrix-sdk 0.19, `rustls-aws-lc-rs`) | `iamb on <hostname>` | verified, [src/worker.rs](https://github.com/ulyssa/iamb/blob/main/src/worker.rs) |
| Robrix | none set, so `matrix-rust-sdk` (`base_client_builder` uses `Client::builder()` without `user_agent`) | rustls aws-lc-rs | `robrix-un-pw`, `robrix-sso` | verified, [src/sliding_sync.rs](https://github.com/project-robius/robrix/blob/main/src/sliding_sync.rs) |
| Fractal | `matrix-rust-sdk` in the session-restore path (`Client::builder()` with no UA) | not read | `APP_NAME` (earlier research) | Partly verified: one function on a GitLab Pages docs mirror at an unknown revision; the login path and Cargo features are unread; gitlab.gnome.org raw returned 406 |

**The premise that "matrix-rust-sdk" is a large population does not hold
up.** The biggest matrix-rust-sdk population, Element X, sends its own
UA. The users of the bare SDK default are Robrix, Fractal (probably),
and an unmeasured number of bots and tools. I found no public count of
`matrix-rust-sdk` UAs.

## 4. Matrix-level identifiers

### OAuth dynamic client registration (spec v1.19, verified)

- **`client_uri` is required.** It must be https, and every other URI
  must be on its host or a subdomain.
- **`client_name`, `logo_uri`, `policy_uri` and `tos_uri` are
  optional.** The server "SHOULD show or link" tos and policy.
- **Native redirect URIs:**
  - a private-use scheme in the reverse DNS of the `client_uri` host;
  - `http://localhost`, `http://127.0.0.1` or `http://[::1]` with no
    port;
  - a claimed https URI.
- **No domain constrains the options.** With no project domain (Q18),
  the loopback redirect is the only practical redirect, and `client_uri`
  must be some project page kyubi legitimately controls.
- **MAS enforcement (verified).** MAS rejects a missing `client_uri`
  unless the admin set `allow_missing_client_uri`, and rejects localhost
  `client_uri`s.
- **What MAS shows (verified).** The consent page shows `client_name`,
  falling back to `client_id`, and the simplified `client_uri`.
- **MAS admin view.** The admin API's OAuth2 and compat session models
  carry `user_agent`, `last_active_ip` and `human_name`
  ([admin/model.rs](https://github.com/element-hq/matrix-authentication-service/blob/main/crates/handlers/src/admin/model.rs)).
  How MAS's admin UI displays client metadata is not read.
- **Identical metadata gets one `client_id` (verified).** For public
  clients, MAS hashes the registration body and reuses the existing
  client ("Reusing existing client", `oauth2/registration.rs` L324-373).
  All kyubi installs with byte-identical metadata therefore share one
  `client_id` per MAS server, which hides individuals among kyubi users.
  Any per-install variation, such as a random redirect path or localized
  fields, would give each install its own `client_id`, and that would
  link the accounts of one install.

### Device display names

- **Spec (verified).** "The display names of devices are publicly
  visible." In `GET /devices`, `display_name` is "Absent if no name has
  been set". `PUT /devices/{id}`: "If not given, the display name is
  unchanged." `/keys/query` returns `unsigned.device_display_name`.
- **Synapse stores the value as sent (verified).** `store_device`
  inserts `display_name: initial_device_display_name`, which is NULL
  when none is sent.
- **Synapse cannot clear a name back to NULL (verified).**
  `PutBody.display_name: StrictStr | None`, and the store only updates
  `if new_display_name is not None`, so `null` leaves the name
  unchanged. `""` passes the length check and is stored.
- **Who sees the name (verified).**
  - Local `/keys/query` uses `include_displaynames=True` by default and
    includes any non-None name, `""` included.
  - Federation queries include names only if
    `allow_device_name_lookup_over_federation` is set, and it defaults
    to `false` (synapse/config/federation.py and config docs).
  - So on Synapse, any local user who can query the user's keys sees the
    device name. Remote users do not, unless the server opts in.
- **Synapse under MAS (verified).** `PUT /devices` still works, and MAS
  also upserts devices with a display name through
  `/_synapse/mas/upsert_device`. Whether a later MAS upsert overwrites
  kyubi's rename is still Q12.
- **tuwunel (verified, main).** Password login stores
  `initial_device_display_name` as given (None if absent) and records
  `last_seen_ip`. Continuwuity was not checked.

### What the homeserver records (verified)

- **Synapse** keeps `last_seen_ip` and `last_seen_user_agent` per
  device, plus `user_ips` rows. `user_ips_max_age` defaults to `28d`.
  - The admin API shows `last_seen_ip` and `last_seen_user_agent` per
    device, and the whois API lists each connection's IP and user agent.
  - The user's own `GET /devices` deletes `last_seen_user_agent` ("only
    for admin access", MSC3852 closed) but returns `last_seen_ip` and
    `last_seen_ts`.
- **MAS** records `user_agent` and `last_active_ip` per session.
- **Effect of the UA choice.** The User-Agent reaches only the
  homeserver and MAS operators, but there it is an indexed, searchable
  column.

### Behavioural fingerprints (verified in matrix-sdk-ui 0.20; the interpretation is inferred)

- **Room list connection.** `RoomListService` uses conn_id `room-list`
  and the list name `all_rooms`. The list starts selective with range
  0-19 and then grows. Its timeline limit is 1, room subscriptions use
  20, and it sends a fixed `DEFAULT_REQUIRED_STATE` (about 20 entries,
  including `m.call.member`, `m.beacon_info` and image packs).
- **Extensions** on that connection: account data, receipts, typing and
  profiles, plus sticky events and thread subscriptions where the client
  asked for them.
- **Encryption connection.** It uses conn_id `encryption`, with poll and
  network timeouts of 30 s.
- **Caching.** The versions, well-known and capabilities caches live 24
  h (`STALE_THRESHOLD`).
- **Request shapes are shared.** Element X (through the FFI), Robrix and
  Fractal send the same shapes, but those shapes change between SDK
  releases, so the shape reveals roughly which SDK version is in use
  whatever the UA says.
- **kyubi's privacy defaults make it stand out** from other
  matrix-rust-sdk clients on the operator side, as a combination: only
  private receipts, no typing notices, offline presence, no pusher, and
  per-account startup jitter. Keep them; they protect real metadata. But
  they mean that "blending in" on the UA is partial at best.

## 5. Recommendation

Each knob reaches a different observer, so the answer is split by knob,
not chosen once for everything. Both changes below **amend accepted D7**
and need a superseding decision record.

### TLS and HTTP: no choice to make, but pin it

- Use the aws-lc-rs provider (matrix-sdk's default). Do not use ring: it
  lacks post-quantum key exchange, and it has a separate fingerprint
  population with no Matrix clients in it.
- Leave every `http2_*` knob at its default, never call
  `http1_title_case_headers`, keep cookies off, and do not enable
  brotli, zstd or deflate.
- **Decide `prefer-post-quantum` explicitly.** It is rustls's own
  default and hides kyubi among Codex-style clients, while the shared
  JA4 stays the same. It also avoids an HRR round trip, which costs real
  time over Tor.
  - My recommendation is to enable it, and to record the decision.
  - The point is that it should not be an accident of feature
    unification.
- **CI checks:**
  - `cargo tree -e features -i rustls` and `-i reqwest` assertions,
    which fail on unexpected features;
  - a test that captures the ClientHello and the request headers against
    a local server and compares them with golden values: JA4
    `t13d1011h2_61a7ad8aa9b6_0d308c48d2a3` (or whatever is decided),
    Akamai `2:0;4:2097152;5:16384;6:16384|5177345|0|m,s,a,p`, and the
    header names
    `authorization, content-type, accept, user-agent, accept-encoding`
    with `accept-encoding: gzip`.
- The current text "that reqwest adds none [Accept-Language] by default
  is inferred" can now be marked checked.

### User-Agent: use `matrix-rust-sdk`, byte-identical to the SDK default

This is a modest call.

- It truthfully names the stack, and the bare-SDK population (Robrix,
  likely Fractal, bots) is the only one kyubi can join.
- It removes the searchable `kyubi` label from `user_ips`, admin views
  and operator logs. That is the label an operator of two colluding
  servers would join on at scale.
- It is identical across a user's accounts either way, so it cannot add
  linkage. It can only widen or narrow the set those accounts hide in.
- Do not make it configurable. Two values split kyubi users into two
  buckets, and the existing D7 reasoning applies.

The honest-minimal UA `kyubi` is the reasonable alternative. Choose it
if helping operators support users counts for more. On password-login
servers, admins then cannot tell kyubi from Robrix or Fractal unless the
user tells them.

The gain from the SDK UA is small and unmeasured:

- The bare-SDK population on any one server may be tiny.
- On MAS and OAuth servers, matrix.org among them since 2025-04-07,
  `client_name` and `client_uri` label the session as kyubi to admins
  anyway.
- A determined operator can recognise kyubi from its behaviour.

### Device display name: send none at password login

This is the strongest recommendation, because the device name is the
only one of these labels that *other users* can see.

- `kyubi` on every device lets any co-member on the same Synapse query
  keys and see that two accounts both run kyubi.
- No name is the SDK default, and Synapse shows nothing for it.
- It cannot be restored later: NULL is reachable only at login, and `""`
  is stored and returned to local key queries, which makes it
  distinctive.
- The UI shows the device ID, and kyubi keeps its own local label for
  "this device".

**OAuth logins.** MAS assigns a name, which may include the browser and
OS, and kyubi can only overwrite it with a non-null string.

- Default to renaming it to `kyubi`. The operator already sees the
  client name, so this only removes the browser and OS.
- Show the user that local users can see it.
- Q12 stays open.

**The generator.** The `kyubi-<word>-<word>` generator puts the same
public label on the device. Drop the prefix, or accept that the label is
there. Even without the prefix, words drawn from kyubi's published lists
remain recognisable.

### OAuth metadata

- Register byte-identical metadata from every install and account:
  - `application_type: native`;
  - `client_name: "kyubi"`;
  - a fixed `client_uri` on a host the project controls;
  - the loopback `http://127.0.0.1/callback` with no port;
  - no `logo_uri`;
  - no localized variants;
  - no tos or policy URI unless they exist on the same host.
- This keeps one shared `client_id` per MAS server.
- Over Tor, the browser hop stays manual, as already designed.

## Sources (primary)

- reqwest 0.13.5: <https://docs.rs/crate/reqwest/0.13.5/source/>
- matrix-sdk 0.20.0:
  <https://github.com/matrix-org/matrix-rust-sdk/tree/matrix-sdk-0.20.0>
- rustls 0.23.46, hyper 1.11.0, h2 0.4.17, tower-http 0.6.11 and
  rustls-platform-verifier 0.7.1: crate sources from static.crates.io
- Thumbprint controlled captures: <https://thumbprint.me/catalog/1112>
  and <https://thumbprint.me/catalog/1114>
- Matrix spec v1.19, Client-Server API:
  <https://spec.matrix.org/v1.19/client-server-api/>
- Synapse develop: <https://github.com/element-hq/synapse/tree/develop>
- MAS main:
  <https://github.com/element-hq/matrix-authentication-service>

## Key facts

- reqwest 0.13.5 ClientBuilder::new inserts only Accept: */*; no default
  User-Agent, Accept-Language or Cookie (read-source-or-docs)
  <<https://docs.rs/crate/reqwest/0.13.5/source/src/async_impl/client.rs>
  L284-285, L1134-1141>
- matrix-sdk 0.20 enables reqwest features stream, gzip, http2,
  rustls-no-provider; with gzip only, tower-http sets Accept-Encoding:
  gzip (values: gzip,br / gzip,deflate,br / zstd,gzip,deflate,br when
  other features are compiled) (read-source-or-docs)
  <<https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/Cargo.toml>
  L185; tower-http 0.6.11 src/compression_utils.rs L27-46>
- matrix-sdk default UA is 'matrix-rust-sdk' only when the SDK builds
  its own client; it adds Authorization: Bearer, Content-Type
  application/json for non-GET (ruma), and Content-Length on streamed
  uploads (read-source-or-docs) (source: matrix-sdk-0.20.0
  src/http_client/native.rs L242, L312; ruma-0.18.0
  crates/ruma-common/src/api/auth_scheme.rs L244 and api.rs L28-30)
- hyper 1.11 h2 client defaults: conn window 5MB, stream window 2MB, max
  frame 16KB, max header list 16KB, push disabled; h2 pseudo-header
  order m,s,a,p; measured Akamai fingerprint
  2:0;4:2097152;5:16384;6:16384|5177345|0|m,s,a,p for reqwest 0.11-0.13
  (read-source-or-docs) (source: hyper-1.11.0 src/proto/h2/client.rs
  L48-52,L106-115; h2-0.4.17 frame/headers.rs;
  <https://thumbprint.me/catalog/1112>)
- reqwest 0.13.5 + rustls 0.23.46 (aws-lc-rs) JA4 is
  t13d1011h2_61a7ad8aa9b6_0d308c48d2a3 (10 suites incl. SCSV, 11
  extensions, sigalgs include ML-DSA 0904-0906, groups
  001d,0017,0018,11ec) (read-source-or-docs) (source: rustls-0.23.46
  src/crypto/aws_lc_rs/mod.rs; <https://thumbprint.me/catalog/1112>
  (controlled capture))
- rustls ring provider JA4 is t13d1011h2_61a7ad8aa9b6_3fcd1a44f3e3; ring
  has no post-quantum group (read-source-or-docs) (source:
  rustls-0.23.46 src/crypto/ring/mod.rs;
  <https://thumbprint.me/catalog/1114>)
- rustls aws-lc-rs default kx order without prefer-post-quantum is
  X25519, P-256, P-384, X25519MLKEM768 with only an X25519 key share;
  prefer-post-quantum is in rustls default features but reqwest,
  hyper-rustls, tokio-rustls, platform-verifier and matrix-sdk all use
  default-features=false (read-source-or-docs) (source: rustls-0.23.46
  src/crypto/aws_lc_rs/mod.rs L248-262, Cargo.toml features;
  client/tls13.rs initial_key_share; reqwest 0.13.5 Cargo.toml)
- rustls randomizes ClientHello extension order (order_seed), sends no
  GREASE, always sends status_request and extended_master_secret;
  signature_algorithms come from the provider and are identical on
  Windows, macOS, Android and Linux via rustls-platform-verifier 0.7.1
  (read-source-or-docs) (source: rustls-0.23.46 msgs/handshake.rs
  L1063-1093, client/hs.rs L215-235; rustls-platform-verifier-0.7.1
  src/verification/*.rs)
- The same aws-lc-rs JA4 is reported for OpenAI Codex CLI and generic
  reqwest clients; the ring JA4 is common among scrapers
  (search-snippet-only) (source:
  github.com/youxuanxue/sub2api/pull/3094,
  github.com/koval01/telegram-me/pull/212, tigrisdata.com/blog/anubis
  (search snippets))
- Element X Android UA: 'Element X/<ver> (<manufacturer> <model>;
  Android <rel>; (source: build id); Sdk <sha>)'; Element X iOS UA
  includes device model, iOS version and screen scale
  (read-source-or-docs) (source: element-x-android develop
  DefaultUserAgentProvider.kt; element-x-ios develop
  UserAgentBuilder.swift)
- iamb sets UA 'iamb' and device name 'iamb on <hostname>'; Robrix sets
  no UA (so 'matrix-rust-sdk') and device names robrix-un-pw /
  robrix-sso; both use rustls-aws-lc-rs (read-source-or-docs) (source:
  github.com/ulyssa/iamb main src/worker.rs L109-123,L1317 and
  Cargo.toml; github.com/project-robius/robrix main src/sliding_sync.rs
  L133-150,L249 and Cargo.toml)
- Fractal's session-restore path builds Client::builder() without
  user_agent (so UA 'matrix-rust-sdk'); login path and TLS features were
  not read (read-source-or-docs) (source:
  fractal-f856bd.pages.gitlab.gnome.org/src/fractal/utils/matrix/mod.rs.html
  (docs mirror, revision unknown))
- matrix-sdk-ffi default features include rustls-aws-lc-rs and the SDK
  xtask builds FFI with default features plus 'sentry'
  (read-source-or-docs) (source: matrix-rust-sdk matrix-sdk-ffi-0.20.0
  bindings/matrix-sdk-ffi/Cargo.toml L25; xtask/src/swift.rs L178,
  kotlin.rs L27)
- Spec v1.19: client_uri is required and https, all other URIs must
  share its host; native redirects may be reverse-DNS schemes or http
  loopback without port; device display names are publicly visible;
  display_name absent if never set; PUT /devices without display_name
  leaves it unchanged (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/>
- MAS consent page loads logo_uri as (source: img src) in the user's
  browser; MAS policy requires logo_uri, tos_uri and policy_uri on the
  client_uri host and rejects missing or localhost client_uri unless
  allow_missing_client_uri (read-source-or-docs) (source:
  element-hq/matrix-authentication-service main
  templates/pages/consent.html L14-21;
  policies/client_registration/client_registration.rego)
- MAS reuses an existing client_id when a public client registers
  byte-identical metadata (SHA-256 digest of the body)
  (read-source-or-docs) (source:
  element-hq/matrix-authentication-service main
  crates/handlers/src/oauth2/registration.rs L324-373)
- MAS admin session models record user_agent, last_active_ip and
  human_name for OAuth2 and compat sessions (read-source-or-docs)
  (source: element-hq/matrix-authentication-service main
  crates/handlers/src/admin/model.rs)
- Synapse stores NULL display name when none is sent at login; PUT
  /devices with null leaves it unchanged; empty string is stored and
  returned to local /keys/query; federation includes device names only
  if allow_device_name_lookup_over_federation (default false)
  (read-source-or-docs) (source: element-hq/synapse develop
  synapse/storage/databases/main/devices.py store_device/update_device,
  rest/client/devices.py PutBody,
  storage/databases/main/end_to_end_keys.py, handlers/e2e_keys.py
  L545,L642, config/federation.py L61)
- Synapse admin APIs expose last_seen_ip and last_seen_user_agent per
  device and per-connection IP and UA in whois; users' own GET /devices
  strips last_seen_user_agent; user_ips_max_age defaults to 28d
  (read-source-or-docs) (source: element-hq/synapse develop
  docs/admin_api/user_admin_api.md, rest/client/devices.py L66-69,
  docs/usage/configuration/config_documentation.md)
- tuwunel stores initial_device_display_name as given (None if absent)
  and records last_seen_ip at login (read-source-or-docs) (source:
  matrix-construct/tuwunel main src/api/client/session/mod.rs L198-206,
  src/service/users/device.rs)
- matrix-sdk-ui 0.20 RoomListService uses conn_id 'room-list', list
  'all_rooms', timeline_limit 1 (subscriptions 20), fixed
  DEFAULT_REQUIRED_STATE; encryption sync uses conn_id 'encryption';
  sliding sync poll and network timeouts default 30 s; versions,
  well-known and capabilities caches use a 24 h stale threshold
  (read-source-or-docs) (source: matrix-rust-sdk matrix-sdk-ui-0.20.0
  room_list_service/mod.rs L79-123, encryption_sync_service.rs L86,
  matrix-sdk sliding_sync/builder.rs L53-54, matrix-sdk-common ttl.rs
  L28)
- matrix.org has run MAS (OAuth next-gen auth) since 2025-04-07
  (search-snippet-only)
  <https://matrix.org/blog/2025/04/morg-now-running-mas/>
- The X25519MLKEM768 selection in the reqwest 0.13.5 capture most likely
  came via HelloRetryRequest, since only an X25519 key share is sent by
  default (inferred) (source: rustls client/tls13.rs initial_key_share
  plus Thumbprint tls_group 11ec)

## Open questions

- Q12 remains: does a later MAS upsert_device overwrite kyubi's PUT
  /devices rename, and what display_name does MAS send to Synapse for
  native clients (client_name plus browser UA)?
- How many sessions on real homeservers send the bare 'matrix-rust-sdk'
  User-Agent? No public data was found; the anonymity-set size for the
  blend-in UA is unmeasured.
- Does any crate in kyubi's planned graph (gpui-pre, gpui-component,
  keyring stores) enable rustls default features (and so
  prefer-post-quantum) or reqwest brotli, zstd or deflate? Needs cargo
  tree -e features once the workspace exists.
- Is rustls's extension order_seed chosen per connection or per
  ClientConfig? If per config, JA3 would be stable per account client
  and could link reconnections across Tor circuits; not traced.
- Which exact rustls and reqwest versions and features do shipped
  Element X Android and iOS builds use (matrix-rust-components-kotlin
  and swift CI)? This decides whether Element X shares kyubi's JA4.
- Fractal's login path, initial device name and TLS features were not
  read (gitlab.gnome.org raw returned 406).
- How continuwuity handles a missing initial_device_display_name, null
  or empty renames, and whether it stores User-Agent per device; not
  checked.
- How MAS's admin UI (not just the admin API model) displays client_name
  and client_uri per session; not read.
- Whether kyubi's privacy defaults (private receipts only, no typing,
  offline presence, no pusher, startup jitter) are already sufficient
  for an operator to classify kyubi with high confidence, making the UA
  choice moot; this needs an empirical comparison of request streams.
- Owner decision needed: amend accepted D7 (UA kyubi becomes
  matrix-rust-sdk; default device name kyubi becomes none at password
  login) and decide whether the kyubi-<word>-<word> generator keeps its
  prefix.
