# Research: privacy, third-party-egress (2026-11-28)

> Research record made on 2026-11-28 by a research agent, while the
> design docs were being written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Third-party egress and real-IP leaks for kyubi (2026-11-28)

**Labels.** **[V]** means a primary source was read: the spec, upstream
source at the named version, or official docs. **[S]** means search
snippet only. **[I]** means inferred. kyubi's docs reserve "verified"
for Verus proofs, so [V] here means "checked".

Nothing was edited. Sources were downloaded only to the scratchpad.
Another agent is editing the docs: `privacy-and-security.md` grew to
1,301 lines during this session, and `architecture.md` gained D16.
Re-read both before merging.

### Findings that change the design

1. **TLS verification fetches outside Tor.**
   - reqwest 0.13.5's `rustls` feature uses
     `rustls_platform_verifier::Verifier` unless `tls_certs_only()` is
     set (`async_impl/client.rs` around L750-790) [V].
   - rustls-platform-verifier 0.7.1 on Windows builds chains with
     `CERT_CHAIN_REVOCATION_CHECK_END_CERT` and
     `dwUrlRetrievalTimeout = 10 s` (`verification/windows.rs` L459-469)
     [V]. Only its test engine sets
     `CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL` [V]. `apple.rs` says the code
     "does not currently limit revocation from fetching information
     online" [V].
   - The OS therefore fetches CRL, OCSP or AIA URLs itself, through its
     own stack and resolver. Those fetches bypass reqwest's SOCKS proxy
     [I, strong]. For a `tor` account the CA's server sees the real IP.
     An OCSP request also names the certificate, and so the homeserver.
     A CRL request names only the CA or a CRL shard.
   - Fix: for `tor`, `tor-external` and `proxy` clients, use
     `tls_certs_only(roots)`. That selects rustls' webpki verifier,
     which makes no network requests [V for the code path]. Load the
     roots locally, either bundled or read once from the OS store.
   - `dependencies.md` lists the platform verifier with no note on this.

2. **The LiveKit Rust SDK has its own sockets and sends a fingerprint.**
   - `livekit` 0.12.1 depends on `libwebrtc ^0.4.2`, `livekit-signaling`
     0.3.0 and `livekit-net` 0.2.0 [V, crates.io]. `livekit-webrtc`
     0.2.0 ("Livekit safe bindings to libwebrtc", last updated
     2023-08-03) is the old name and is not used [V].
   - `livekit-signaling` always adds `os`, `os_version`, `device_model`,
     `sdk` and `version` to the signalling URL, or to the `JoinRequest`
     on the v1 path (`lib.rs` L1166-1197) [V].
   - `livekit-net`'s `native` feature brings in its own reqwest 0.12
     client and a tokio-tungstenite WebSocket. That WebSocket honours
     only `HTTP(S)_PROXY`, through HTTP CONNECT, and has no SOCKS
     support [V].
   - Region failover fetches `/settings/regions` [V].
   - `livekit`'s default feature is `native`. Without it there is no
     built-in transport, and connecting fails with
     `TransportNotConfigured` until `livekit_net::set_ws_client` and
     `set_http_client` are called. These hooks are process-wide and the
     first registration wins [V].
   - Recommendation: build `livekit` with `default-features = false` and
     inject transports that call kyubi-net. The dispatcher must pick the
     account from the call context, because one transport serves every
     account [I]. Patch out the OS and device fields.

3. **libwebrtc as LiveKit ships it exposes one privacy setting.**
   - `libwebrtc` 0.4.2's `RtcConfiguration` has `ice_servers`,
     `continual_gathering_policy`,
     `ice_transport_type {Relay, NoHost, All}` and `enable_sctp_snap`
     [V]. webrtc-sys 0.3.55 copies only those four into the native
     configuration (`peer_connection.cpp` L35-60) [V], and builds from
     webrtc-sdk `m150_release` [V].
   - Native m150 also has these settings, none reachable from Rust [V]:
     - `disable_link_local_networks`, `max_ipv6_networks`,
       `tcp_candidate_policy`, `candidate_network_policy` and
       `vpn_preference`;
     - port-allocator flags, including
       `PORTALLOCATOR_DISABLE_UDP_RELAY`. Its comment says UDP to a
       relay through a proxy "will leak the IP address";
     - `PORTALLOCATOR_DISABLE_ADAPTER_ENUMERATION`, which binds to the
       OS default route "to avoid any local or public IP leakage";
     - the factory's `network_ignore_mask`.
   - `NetworkManager::GetMdnsResponder()` returns `nullptr` by default
     [V]. Host candidates therefore carry raw LAN and IPv6 addresses.
   - libwebrtc no longer contains proxy sockets. `rtc_base/proxy_info.h`
     exists at m114 and is missing at m150, and `socket_adapters.h`
     keeps only `AsyncSSLSocket` [V]. TURN host names go through the
     socket factory's resolver, which is system DNS [V].

4. **Tenor is gone, and Giphy tracks per user.**
   - Tenor: "As of Jan 2026, we are no longer accepting new API clients"
     [V, developers.google.com]. The API was decommissioned on
     2026-06-30 [S, Tenor Help and press].
   - Giphy asks clients to send pingbacks on every view, click and send
     to `giphy-analytics.giphy.com`, with a `customer_id` that stays the
     same per user. It "highly recommend[s]" this. It also requires
     separate keys per platform and section, and "Powered by GIPHY"
     attribution [S, developers.giphy.com].

5. **Recall honours the capture flag.** Microsoft: "By setting the flag
   `WDA_EXCLUDEFROMCAPTURE`, the window content won't show up in Recall
   or any other screenshot application" [V, Manage Recall]. kyubi's
   `privacy.screen_capture.exclude` defaults to `false`, so by default
   kyubi appears in Recall snapshots.

6. **Discovery must wait until the network policy exists.** matrix-sdk
   0.20 sends the `.well-known` GET through the `http_client` the
   builder was given (`homeserver_config.rs` L194-213) [V]. kyubi's
   policy guarantee therefore holds only if the kyubi-net client for the
   chosen policy is built before `ClientBuilder::build()`.

### 1. Server discovery

- The spec says: "Auto-discovery should only be done at login time". The
  client sends a GET to `https://hostname/.well-known/matrix/client`,
  and extra keys "MUST follow the Java package naming convention" [V,
  v1.19].
- The domain owner learns the user's IP and time, and that someone wants
  this server, before any account exists. The delegated `base_url` host
  then receives `/versions`.
- Rules:
  - Onboarding asks for the network policy first and the server name
    second.
  - Discovery runs only on submit, never per keystroke. Each partial
    domain would contact a different host [I].
  - Requests made before the account exists use a throwaway Tor
    isolation slot, so a failed attempt is not linked to the account.
- NeoChat lets users set a proxy only after login: the anti-pattern [S,
  prior-art.md].
- `m.identity_server`, `m.tile_server` and `m.integrations` are never
  acted on automatically.
- `ClientBuilder::disable_well_known_lookup` also makes
  `Client::tile_server()` return `None` and drops the `m.rtc_foci`
  fallback [V].

### 2. URL previews

- **`/preview_url`.** The spec says "Clients should consider avoiding
  this endpoint for URLs posted in encrypted rooms" [V]. The homeserver
  sees the URL. The site sees the homeserver's IP and the timing.
- **Client-side fetch or oEmbed.** The site sees the IP or Tor exit, the
  full URL, the User-Agent, and a timestamp that tracks when the user
  read the message. oEmbed adds a second provider. An attacker who posts
  a unique URL learns when, and from where, the target read it [I].
- **MSC4095 bundled previews.** Recipients fetch only `mxc://` media,
  through their own homeserver.
- Keep the current defaults. If client-side fetching is added, run it
  only when the sender asks for a preview in the composer, then bundle
  the result, so recipients never fetch. Never fetch on receive.

### 3. GIF search

- Giphy learns the query, the IP, the `customer_id`, view, click and
  send timing, and the app key, which all kyubi users would share [I].
- Element has no built-in GIF search. GIFs come through sticker-picker
  widgets [S].
- Release 1: no GIF provider.
- Later:
  - off by default;
  - requests follow the account's policy, with one isolation token per
    destination;
  - a random `customer_id` per session, if Giphy's terms allow it;
  - the picked GIF is re-uploaded as `mxc://`, so recipients never
    contact the provider [S, NexSpeak];
  - a server-side media proxy such as gomuks gifproxy is the better
    option [S].

### 4. Location tiles

- The well-known key is `m.tile_server` with `map_style_url`; the
  unstable name is `org.matrix.msc3488.tile_server` [V, MSC3488 PR and
  Element Web `config.md`]. matrix-sdk 0.20 exposes
  `Client::tile_server() -> TileServerInfo { map_style_url }` [V].
- **Element Web** uses `map_style_url`, which the well-known overrides
  [V]. Element's documented fallback is its own MapTiler key [S].
- **Element X Android** uses the homeserver's config first, then a
  MapTiler key built in at compile time. With neither, it hides location
  sharing (PRs #7911 and #7915) [S].
- What a tile request reveals:
  - At high zoom, a tile's z/x/y gives the shared location to within
    tens of metres. Static-map URLs carry the latitude and longitude
    directly [I].
  - A `style.json` can name further hosts for tiles, sprites and glyphs
    [I].
- Keep the design in `features-and-mscs.md`: coordinates as text. "Show
  map" happens only on click, through the account's policy, with a token
  per request, and only from `m.tile_server`, never from a built-in key.

### 5. Calls

**Legacy 1:1 VoIP.**

- `/voip/turnServer` returns `username`, `password`, `ttl` and `uris`
  (`turn:` and `turns:` with `transport=udp|tcp`) [V].
- Candidates travel in `m.call.invite` and `m.call.candidates` events
  [V]. They reach the peer. In unencrypted rooms they also reach every
  server in the room [I].
- The peer receives three kinds of candidate:
  - host candidates: LAN and global IPv6 addresses;
  - server-reflexive candidates: the public IP, learned through STUN;
  - relay candidates: the TURN server's address.

**MatrixRTC.**

- matrix-sdk 0.20 discovers transports with
  `GET /_matrix/client/v1/rtc/transports` (MSC4143) and falls back to
  `m.rtc_foci` [V].
- It gets the SFU JWT from the homeserver's `/rtc/livekit/get_token`.
  The request carries the SFU `url`, `room_id`, `slot_id`, `member_id`
  and the `server_name` of the member who advertised the SFU [V].
- The SFU can belong to another user's homeserver, so joining a call is
  a direct third-party connection [I].
- Element clients bundle Element Call and no longer load it from
  call.element.io [S].
- The SDK has no direct path to an external token service, and kyubi
  should not add one.

**How ICE leaks.** RFC 8828 [V]:

- A split-tunnel VPN reveals "the ISP public address over which the VPN
  is running".
- NAT reveals private RFC 1918 addresses.
- Behind a proxy, "STUN checks will bypass the proxy and reveal the
  public IP".
- IPv4-only tunnels also leave IPv6 host and server-reflexive candidates
  exposed [I].

**UDP and Tor.**

- "Tor currently only supports delivering two kinds of traffic to the
  internet: TCP data streams, and a certain limited subset of DNS
  requests." Proposal 339 (UDP over Tor) is accepted but not implemented
  [V].
- TURN over TCP or TLS on port 443 through SOCKS would work in
  principle. It would need a custom `PacketSocketFactory` and resolver,
  and webrtc-sys exposes neither [V for the absence; I for feasibility].

**What Relay mode buys.**

- With `Relay`, only relay candidates are signalled [V].
- livekit 0.12.1 keeps a caller-set `Relay`. A server's `force_relay`
  can only move it to `Relay`. Caller-supplied `ice_servers` replace the
  server's list (`rtc_session.rs` L3113-3134) [V].
- With an SFU, candidates go to the SFU, not to peers. Relay hides LAN
  and IPv6 host addresses from the SFU operator and nothing more.
- Adapter enumeration still happens unless `DISABLE_ADAPTER_ENUMERATION`
  is set [V]. The allocator likely opens TURN allocations on every
  interface, so under split tunnelling the TURN operator would still see
  the ISP address [I].
- Forced Relay may fail when the JoinResponse lists no TURN servers
  [open].

**Recommendation.**

- Calls stay inactive for `tor` and `tor-external` (already decided).
- `proxy`: off. If the user enables calls, warn that the SFU and TURN
  operator sees the real IP.
- `direct`:
  - inject kyubi-net transports and patch out the OS fields;
  - name the SFU's server before joining;
  - make Relay the default only after testing it against LiveKit's
    built-in TURN;
  - patch webrtc-sys to expose adapter enumeration, IPv6, link-local and
    the TCP policy.

### 6. Integration managers, widgets, webviews

Integration managers receive an OpenID token, which gives them the MXID.
A webview has its own network stack, DNS, WebRTC, cookies and
fingerprint [I]. Keep "never loaded", and keep `Webview` modules
inactive on Tor accounts.

### 7-9. Identity servers, push, updates, crash reports

These are already decided and consistent with the spec. With
UnifiedPush, the distributor keeps a connection open from the real IP
[I]. There is no update check and no crash upload. OS package managers
do their own networking outside kyubi.

### 10. Links and permalinks

- The spec allows `a href` schemes `https`, `http`, `ftp`, `mailto` and
  `magnet` [V].
- matrix.to "is not meant to be interpreted as an available web service"
  [V]. Parse matrix.to and `matrix:` links locally and never fetch
  matrix.to.
- Opening a link in the system browser bypasses the account's policy. It
  exposes the real IP, the browser's fingerprint and the click time.
  - Tor accounts: copy the link only.
  - Other accounts: confirm, showing the full URL.
- `magnet:` launches a torrent client, whose DHT exposes the IP [I].
- Never linkify UNC paths or `file:` URLs. On Windows they can trigger
  SMB or NTLM traffic to an attacker's host [I].

### 11. External images

`img src` must be "a Matrix Content (mxc://) URI" [V]. kyubi's sanitizer
rule matches the spec.

### 12. OS side channels

- **Windows toasts.** The per-user `wpndatabase.db` stores toast
  payloads [S]. `ToastNotification.ExpiresOnReboot` and
  `ToastNotificationHistory.Clear()` and `Remove()` exist [V]. Use them,
  and clear history on lock and on exit.
- **Recent documents.** The file dialog's `FOS_DONTADDTORECENT` flag
  skips `SHAddToRecentDocs` [V].
- **Saved files.** Write no Mark-of-the-Web `HostUrl`, which would
  contain the media URL [I]. Saved files can still be indexed and
  thumbnailed by the OS [I]. Search indexing scope is set through
  `ISearchCrawlScopeManager` [S].
- **Recall.** Set `WDA_EXCLUDEFROMCAPTURE` by default on Windows. This
  also hides kyubi from screen sharing, and the setting must say so.
- **macOS and Linux.**
  - macOS: the Notification Center database, Spotlight (a `.noindex`
    directory suffix excludes a directory), `kMDItemWhereFroms` and the
    quarantine attribute [I]. `sharingType = .none` has no effect on
    macOS 15 and later [S].
  - Linux: GTK's `recently-used.xbel`, Tracker or Baloo indexing, and
    notification-daemon history [I].

### VPN real-IP leak vectors

| Vector | Can kyubi prevent it? |
|---|---|
| IPv6 traffic when the tunnel is IPv4-only | Its own traffic: yes, through proxy or Tor. On `direct`, only by binding to IPv4 [I] |
| DNS sent to the ISP resolver | Its own lookups: yes (`socks5h`). The OS's: no |
| UDP and STUN, ICE host and server-reflexive candidates | Partly: no calls on Tor. Relay hides host candidates only |
| Split tunnelling and per-app exclusions | No: warn |
| Fetches delegated to the OS (TLS revocation, browser, ShellExecute) | Yes, by never delegating |
| OS connectivity checks, NTP, OS updates | No: warn |
| VPN drop with no kill switch | `tor` and `proxy` fail closed; `direct` cannot tell |
| WebRTC inside a webview | Yes: kyubi has no webview |

### Egress inventory (proposed)

The `tor` and `tor-external` policies share one column. They differ in
rows 1 and 18: the embedded helper versus the user's own Tor. Row 19
applies to `tor-external` and `proxy` only.

| # | Path | Destination class | Transport | What it reveals | tor / tor-external | proxy | direct | Default |
|---|---|---|---|---|---|---|---|---|
| 1 | `.well-known`, `/versions` at onboarding | homeserver (domain and delegated host) | TCP | IP or exit, time, chosen server | SOCKS, throwaway slot | proxy | direct | on submit, after the policy is chosen |
| 2 | C-S API: sync, OAuth issuer and account-management URLs, QR rendezvous, RTC endpoints | homeserver (the OAuth issuer may be another host) | TCP | as in the threat model | SOCKS, account slot | proxy | direct | on |
| 3 | Authenticated media, including CDN redirects | homeserver; CDN | TCP | media ID, time | SOCKS | proxy | direct | `joined` |
| 4 | TLS revocation and AIA fetches | OS to CA | OS stack | real IP; CA or certificate | forbidden: `tls_certs_only` | forbidden | allowed | fixed |
| 5 | `/preview_url` | homeserver, then site | TCP | URL to the homeserver | SOCKS | proxy | direct | off; never in E2EE rooms |
| 6 | Client-side preview or oEmbed | third party | TCP | IP or exit, URL, read time | token per destination | proxy | direct | absent |
| 7 | GIF provider | third party | TCP | query, ID, timing | token per destination | proxy | direct | absent |
| 8 | Map style and tiles | third party | TCP | pinned location, IP | token per request | proxy | direct | off; click only |
| 9 | Policy-server well-known | other homeserver | TCP | IP, room interest | SOCKS | proxy | direct | through kyubi-net only |
| 10 | Legacy VoIP | peer, TURN | UDP or TCP | real IP, LAN, IPv6 | blocked | blocked | Relay | module absent |
| 11 | LiveKit signalling and region fetch | SFU operator | TCP (WSS) | IP, JWT identity, OS (unless patched) | blocked | warn | injected kyubi-net transport | off |
| 12 | LiveKit and TURN media | SFU or TURN operator | UDP or TCP | real IP; host candidates without Relay | blocked | warn | Relay after testing | off |
| 13 | Widgets, integration managers, webviews | third party | any | all, including MXID | blocked | blocked | blocked | never |
| 14 | Identity server | third party | TCP | hashed 3PIDs, MXID | SOCKS | proxy | direct | none |
| 15 | Push gateway or distributor | homeserver to gateway | n/a | event IDs | n/a | n/a | n/a | none |
| 16 | Updates, crash reports, analytics | none | none | nothing | none | none | none | none |
| 17 | Link opened in the browser | OS or browser | outside the policy | real IP, URL | copy only | confirm, warn | confirm | click only |
| 18 | Tor bootstrap, bridges, pluggable transports | Tor network | TCP (a PT may differ) | real IP to guard or bridge | helper, or the user's Tor | n/a | n/a | when needed |
| 19 | Proxy host name lookup | OS resolver | UDP | proxy host | warn; IP literal | warn; IP literal | n/a | warn |
| 20 | Notifications, Recall, saved files | OS | local | content, file names | same for all | same | same | `generic`; exclude from capture; no recent-docs entry |

### Third-party egress review checklist

These extend D16's five requirements: off by default; through kyubi-net;
one isolation token per request over Tor; a statement of what the third
party learns; a row in the inventory.

1. **Flag.** Off by default and `tighten-only`. A space-scope value
   cannot turn it on.
2. **Classification.** The feature declares its destination class and
   transport (TCP or UDP) in `Gate::transport`.
3. **Ordering.** No request leaves before the account's network policy
   exists, including requests made before an account exists.
4. **Trigger.** Third-party fetches happen only on an explicit user
   action. None on receive, render, hover or prefetch, because a sender
   could trigger those.
5. **Dependency socket audit.** `cargo tree` and grep for second reqwest
   versions, tungstenite, `TcpStream` and `UdpSocket`, readers of
   `HTTP_PROXY`, and DNS resolvers. Inject transports or block the
   feature.
6. **No OS delegation.** Nothing is handed to the OS to fetch: TLS
   revocation, browser opens, ShellExecute, notification images,
   webviews.
7. **Real-IP review.** Check UDP, STUN and ICE candidates, IPv6, DNS and
   split tunnelling, and how each behaves under each network policy.
8. **Fingerprint.** User-Agent `kyubi`; no `Referer`, cookies,
   `Accept-Language` or OS fields; no stable cross-session identifiers
   or shared API keys without disclosure.
9. **Content leaving.** EXIF, file names, language and timezone.
10. **Linkage.** No cache or connection shared across accounts. D11's
    timing rules apply.
11. **Local artefacts.** Notifications, recent-file lists, thumbnails,
    indexes and Mark-of-the-Web metadata.
12. **Tests.** Extend `tor_policy_never_connects_directly` to the
    feature, and add a test that fails if any UDP socket opens under a
    Tor policy.
13. **Disclosure.** The UI names the destination before the first
    request.

## Key facts

- reqwest 0.13.5 with the rustls feature uses
  rustls_platform_verifier::Verifier unless tls_certs_only() is set;
  tls_certs_only selects the rustls webpki verifier with the given roots
  (read-source-or-docs) (source: reqwest-0.13.5 src/async_impl/client.rs
  L740-790, L1902-1906 (crates.io tarball))
- rustls-platform-verifier 0.7.1 on Windows sets
  CERT_CHAIN_REVOCATION_CHECK_END_CERT and a 10 s dwUrlRetrievalTimeout;
  only its test engine uses CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL.
  apple.rs notes it does not limit online revocation fetching. That the
  OS then makes these fetches outside the SOCKS proxy is inferred
  (read-source-or-docs) (source: rustls-platform-verifier-0.7.1
  src/verification/windows.rs L245-300, L459-469; apple.rs L186)
- livekit-signaling 0.3.0 always sends os, os_version, device_model, sdk
  and version in the signalling URL or JoinRequest (read-source-or-docs)
  (source: livekit-signaling-0.3.0 src/lib.rs L1166-1197)
- livekit-net 0.2.0's native feature uses its own reqwest 0.12 client
  and a tokio-tungstenite WebSocket that honours only HTTP(S)_PROXY via
  HTTP CONNECT; set_ws_client and set_http_client are process-wide,
  first registration wins; livekit 0.12.1's default feature is native
  (read-source-or-docs) (source: livekit-net-0.2.0 Cargo.toml
  [features], src/lib.rs L47-62, src/native/proxy.rs; livekit-0.12.1
  Cargo.toml)
- libwebrtc 0.4.2 RtcConfiguration exposes only ice_servers,
  continual_gathering_policy, ice_transport_type {Relay, NoHost, All}
  and enable_sctp_snap; webrtc-sys 0.3.55 copies only these into the
  native config and builds from webrtc-sdk m150_release
  (read-source-or-docs) (source: libwebrtc-0.4.2
  src/peer_connection_factory.rs L31-74; webrtc-sys-0.3.55
  src/peer_connection.cpp L35-60, libwebrtc/.gclient)
- livekit 0.12.1 keeps a caller-set Relay, switches to Relay on server
  force_relay, and uses caller ice_servers instead of the server's when
  the caller supplies them (read-source-or-docs) (source: livekit-0.12.1
  src/rtc_engine/rtc_session.rs L3113-3134)
- In libwebrtc m150, NetworkManager::GetMdnsResponder returns nullptr by
  default; adapters are enumerated unless
  PORTALLOCATOR_DISABLE_ADAPTER_ENUMERATION is set, which binds to the
  default route to avoid IP leakage; rtc_base/proxy_info.h exists at
  m114 and is missing at m150 (read-source-or-docs) (source:
  webrtc-sdk/webrtc m150_release rtc_base/network.cc L326,
  p2p/client/basic_port_allocator.cc L668-700,
  p2p/base/port_allocator.h; raw.githubusercontent HTTP 200 for m114 and
  404 for m150 proxy_info.h)
- The spec allows img src only as an mxc:// URI; a href schemes are
  https, http, ftp, mailto and magnet (read-source-or-docs)
  <<https://spec.matrix.org/v1.19/client-server-api/> (m.room.message
  HTML section)>
- /preview_url: 'Clients should consider avoiding this endpoint for URLs
  posted in encrypted rooms'; /voip/turnServer returns username,
  password, ttl and uris (read-source-or-docs)
  <https://spec.matrix.org/v1.19/client-server-api/>
- matrix.to 'is not meant to be interpreted as an available web
  service'; both matrix.to and matrix: URIs are valid
  (read-source-or-docs) <https://spec.matrix.org/v1.19/appendices/>
- matrix-sdk 0.20 sends well-known discovery through the supplied
  http_client, exposes Client::tile_server() with map_style_url, has
  disable_well_known_lookup, discovers RTC transports via
  /v1/rtc/transports with an m.rtc_foci fallback, and gets the LiveKit
  JWT from the homeserver's /rtc/livekit/get_token (read-source-or-docs)
  (source: matrix-sdk-0.20.0 src/client/builder/homeserver_config.rs
  L194-213; src/client/mod.rs L2970-3280)
- The tile server well-known key is m.tile_server with map_style_url
  (unstable org.matrix.msc3488.tile_server); Element Web's map_style_url
  config is overridden by it (read-source-or-docs) (source: element-web
  docs/config.md (develop); MSC3488 PR #3488 files view)
- Element's default map fallback is its own MapTiler key; Element X
  Android prefers the homeserver config, then a build-time MapTiler key,
  and hides location sharing without either (search-snippet-only)
  (source: docs.element.io location sharing; element-x-android PRs #7911
  and #7915)
- Tenor no longer accepts new API clients as of January 2026; the API
  was decommissioned on 2026-06-30 (read-source-or-docs)
  <<https://developers.google.com/tenor/guides/quickstart> (read); Tenor
  Help 10455265 and press (snippets)>
- Giphy asks for pingbacks on view, click and send with a consistent
  customer_id per user, keys per platform, and 'Powered by GIPHY'
  attribution (search-snippet-only)
  <https://developers.giphy.com/docs/api/>
- Setting WDA_EXCLUDEFROMCAPTURE keeps window content out of Recall and
  other screenshot apps (read-source-or-docs)
  <<https://learn.microsoft.com/en-us/windows/client-management/manage-recall>
  (Information for developers)>
- RFC 8828: split-tunnel VPNs expose the ISP public address; NAT exposes
  private addresses; behind a proxy, STUN checks bypass it and reveal
  the public IP; Mode 4 forces media through the proxy over TCP
  (read-source-or-docs) <https://www.rfc-editor.org/rfc/rfc8828.txt>
- Tor carries only TCP streams and a limited subset of DNS; Proposal 339
  (UDP over Tor) is accepted but not implemented (read-source-or-docs)
  <https://spec.torproject.org/proposals/339-udp-over-tor.html>
- ToastNotificationHistory.Clear/Remove and
  ToastNotification.ExpiresOnReboot exist; FOS_DONTADDTORECENT keeps the
  file dialog from calling SHAddToRecentDocs (read-source-or-docs)
  (source: learn.microsoft.com WinRT ToastNotificationHistory and
  ExpiresOnReboot pages; IFileDialog SetOptions docs)
- Windows keeps toast payloads in a per-user wpndatabase.db
  (search-snippet-only) (source: MDPI Forensic Sci. 2022 (doi
  10.3390/forensicsci2010007); artefacts.help)
- Element clients bundle the Element Call embedded package instead of
  loading call.element.io (search-snippet-only) (source:
  element-hq/element-call README; element-meta issue #2371)

## Open questions

- Does libwebrtc m150 with ice_transport_type Relay still open TURN
  allocations on every enumerated interface, exposing the ISP address
  under split tunnelling? Needs a test or a patched webrtc-sys exposing
  PORTALLOCATOR_DISABLE_ADAPTER_ENUMERATION.
- Does forced Relay work against LiveKit's built-in TURN when the
  JoinResponse carries no ICE servers?
- Will LiveKit upstream accept a patch to suppress the os, os_version
  and device_model fields, or must kyubi fork livekit-signaling?
- How should one process-wide livekit_net transport route each call to
  the right account's kyubi-net client?
- Is tls_certs_only with bundled webpki roots acceptable for direct
  accounts too, given it loses OS revocation and enterprise roots, or
  only for tor, tor-external and proxy?
- Do Giphy's terms allow a fresh random customer_id per session?
- Does the LiveKit JWT identity contain the MXID or device ID in clear,
  or a hash? (Not checked in lk-jwt-service or Synapse.)
- Should privacy.screen_capture.exclude default to true on Windows,
  given it also hides kyubi from screen sharing?
- Do Windows IME cloud suggestions or touch-keyboard prediction send
  composer text off the machine, and can a GPUI input opt out?
- Does the macOS Security framework make revocation fetches outside the
  app's proxy, as on Windows? apple.rs suggests it may.
