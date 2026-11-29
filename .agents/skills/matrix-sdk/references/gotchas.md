# Gotchas, in full

Each one defeats a reasonable assumption. SKILL.md lists them by number
with one line each; this file holds the evidence. SDK facts were read in
the source at tag `matrix-sdk-0.20.0` on 2026-11-28, and source paths
are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`,
with line numbers for that tag. reqwest paths are relative to the
`reqwest` 0.13.5 crate source, the version matrix-sdk 0.20.0 pins. Keep
the numbers in step with SKILL.md. If the lockfile has another version,
re-read each cited line before relying on it.

## Index by topic

- Transport and HTTP client: 1, 2, 3, 4, 5
- Building, stores and sync: 6, 7, 8, 14, 15, 16
- Timeline, receipts and sending: 9, 10, 11, 12, 13
- Encryption and key sharing: 17, 18, 19, 20, 30
- Sessions, media, devices and OAuth: 21, 22, 23, 32
- Rooms, events and ruma: 24, 25, 26, 27, 31
- Upgrades, tests and fingerprinting: 28, 29, 33

## Gotchas

1. **`http_client()` disables builder settings.**
   `ClientBuilder::http_client` is "mutually exclusive" with `proxy`,
   `user_agent`, `disable_ssl_verification` and the root-certificate
   options (`matrix-sdk/src/client/builder/mod.rs` L488–499). Set proxy,
   UA and TLS on the reqwest builder. The SDK's own client falls back to
   the literal UA `matrix-rust-sdk`
   (`matrix-sdk/src/http_client/native.rs` L242); the SDK exports no
   constant for it. reqwest 0.13.5's builder inserts only `Accept: */*`
   and sets no User-Agent, so leaving it unset sends none, which also
   differs from SDK-built clients. A project that wants to send exactly
   the SDK default should hold it as its own constant and add a test
   that compares it with the literal in the pinned SDK source, so an SDK
   bump that changes the default fails the test. Keep
   `min_tls_version(TLS_1_2)`, which the SDK's own client sets (L247).
2. **`ClientBuilder::proxy` is documented "only HTTP proxies"** (builder
   L432) but calls `reqwest::Proxy::all(url)` (native.rs L271). Prefer
   setting the proxy on the reqwest builder. In any proxy URL,
   `socks5://` resolves names locally and leaks DNS; only `socks5h://`
   resolves at the proxy (reqwest `src/connect.rs` L540–541).
3. **reqwest adds the system proxy** (environment variables such as
   `HTTP_PROXY` and `ALL_PROXY`, and OS settings) unless the builder
   calls `.proxy(..)` or `.no_proxy()` (reqwest
   `src/async_impl/client.rs` L417, L1423–1440). Give every client
   exactly one `Proxy::all` or `.no_proxy()`: a direct client calls
   `.no_proxy()`, so nothing reads a proxy from the environment or the
   OS unasked.
4. **`Client::builder()` without `.http_client(..)`** builds its own
   reqwest client with UA `matrix-rust-sdk` and the system proxy
   (native.rs L241–272).
5. **Timeouts with a custom client.** Read from source on 2026-11-28,
   untested: `RequestConfig::timeout` (default 30 s,
   `http_client/mod.rs` L51) is applied per request, also to a custom
   client (native.rs L319); `RequestConfig::read_timeout` reaches only
   SDK-built clients (builder L709–713); media downloads use
   `Duration::MAX` (`media.rs` L822–828). A test still has to confirm
   it. Slow transports such as Tor need their own timeout values, which
   this skill does not choose.
6. **Sliding sync version, three cases.** The builder default is
   `VersionBuilder::Unstable` with no discovery (builder L159), so
   `build()` succeeds against any server and syncing fails later.
   `Version::None` makes `SlidingSyncBuilder::build` fail with
   `VersionIsMissing` (`sliding_sync/builder.rs` L279). `Discover` on a
   server without MSC4186 makes `ClientBuilder::build()` itself fail
   with `ClientBuildError::SlidingSyncVersion(NoVersionIsSet)` (builder
   L1004, `sliding_sync/client.rs` L169–179). Map that error to "server
   not supported".
7. **`build()` uses the network.** Server-name discovery and, with
   `Discover`, `GET /versions` run inside `build()` (builder L721–727).
   An offline restore with `Discover` fails. No offline-restore recipe
   is verified; one option is in
   [client-and-sync.md](client-and-sync.md#what-the-builder-does-on-the-network).
8. **Presence resets on every build.** The sync presence is in memory
   and starts `Online` in each `build()` (builder L786).
   `set_presence(.., false)` only sets that default and sends nothing
   (`client/mod.rs` L945–962).
9. **Receipts and typing are call-site rules, not SDK switches.**
   `Timeline::mark_as_read(receipt_type)` sends the type you pass
   (`matrix-sdk-ui/src/timeline/mod.rs` L1101); `Room::typing_notice`
   sends (`room/mod.rs` L2212).
10. **`TimelineBuilder::new` tracks no receipts**
    (`TimelineSettings::default`, `timeline/controller/mod.rs` L276) and
    shows threaded replies inline (`timeline/builder.rs` L58–65).
    `room.timeline_builder()` from `RoomExt` turns on `AllEvents`
    tracking (`timeline/traits.rs` L80). Choose both explicitly.
11. **`default_event_filter` drops unknown message-like types** and
    unknown `msgtype`s, and keeps every state event
    (`timeline/controller/mod.rs` L293). Compose a filter that ORs the
    default with your own admitted types, or custom events never reach a
    renderer.
12. **`Timeline::send` takes `AnyMessageLikeEventContent` only**
    (`timeline/mod.rs` L408). Custom types go through
    `RoomSendQueue::send_raw(content, event_type)` (`send_queue/mod.rs`
    L594), whose argument order is the reverse of
    `Room::send_raw(event_type, content)` (`room/mod.rs` L2743).
    `Room::send*` bypasses the send queue: no local echo.
13. **The send queue disables itself** for the whole Client after
    repeated failures (`send_queue/mod.rs` L589–593). Watch
    `subscribe_errors()` (L406) and call `set_enabled(true)` (L346) once
    the network is back.
14. **`sqlite_store(path, passphrase)` runs the KDF on every open**: it
    calls `SqliteStoreConfig::passphrase` (builder L304–310). Use
    `sqlite_store_with_config_and_cache_path` (builder L333) with
    `SqliteStoreConfig::with_low_memory_config(path).key(Some(&key))`
    (`matrix-sdk-sqlite/src/lib.rs` L147, L210) and a random
    high-entropy key.
15. **Four fixed file names per directory**: `matrix-sdk-state.sqlite3`,
    `-crypto`, `-event-cache`, `-media` (`state_store.rs` L79,
    `crypto_store.rs` L69, `event_cache_store.rs` L73, `media_store.rs`
    L69). Two accounts sharing a directory share a store. Never do it.
16. **Crypto defaults are lax.** `CollectStrategy::AllDevices` is
    `#[default]`
    (`matrix-sdk-crypto/src/session_manager/group_sessions/share_strategy.rs`
    L52) and the builder sets `TrustRequirement::Untrusted` (builder
    L177–179). Prefer `IdentityBasedStrategy` and `CrossSignedOrLegacy`
    (MSC4153, a recommendation since spec v1.18). These types are
    imported from `matrix_sdk_base::crypto`; matrix-sdk does not
    re-export them, so the crate that builds the Client needs
    `matrix-sdk-base` as a direct dependency at the same version as
    `matrix-sdk`. They are fixed at build, so changing them rebuilds the
    Client.
17. **Imported keys stay `AuthenticityNotGuaranteed` forever.** File
    imports get `SenderData::legacy()` and `is_owner_of_session` returns
    false for them (`matrix-sdk-crypto/src/identities/device.rs`
    L187–212). Never hide or downgrade the shield. Whether they still
    decrypt under `CrossSignedOrLegacy` after sender-data recalculation
    is untested.
18. **`m.forwarded_room_key` across users is rejected** both ways
    (`matrix-sdk-crypto/src/gossiping/machine.rs` L749,
    `should_accept_forward` L1122).
19. **MSC4268 is on by default and runs inside `invite_user_by_id`**,
    before the invite request (`room/mod.rs` L2140–2148). An error from
    `share_room_history` (`room/shared_room_history.rs` L39) aborts the
    invite. It silently shares nothing without own cross-signing or when
    history visibility is `joined` or `invited`. The only switch is the
    builder input, so there is no per-call "invite without history";
    decide what the UI offers after a failed share.
20. **`OlmMachine` is `pub(crate)`** (`encryption/mod.rs` L637). Moving
    keys between two local accounts is file-based:
    `export_room_keys(path, passphrase, predicate)` (L1866) and
    `import_room_keys(path, passphrase)` (L1927). The export predicate
    is the only filter. No in-memory store-to-store API exists in 0.20.
21. **Sessions are not persisted for you.** Store the session securely
    (an OS keyring, for example) after login and on every
    `SessionChange::TokensRefreshed` from
    `subscribe_to_session_changes()` (`client/mod.rs` L190, L4055).
    `Client::session()` returns `AuthSession`, which is not serde;
    persist the `MatrixSession` or `OAuthSession` inside it (both derive
    `Serialize`; the OAuth one carries the client ID), tagged with its
    kind (`authentication/mod.rs` L190–199). `handle_refresh_tokens()`
    is off by default (builder L537). On `SessionChange::UnknownToken`,
    read `soft_logout` and decide the next account state explicitly;
    stop sync and sending.
22. **Media falls back to unauthenticated endpoints.**
    `DefaultMediaFetcher` uses the deprecated `/v3` media endpoints when
    the server's `/versions` lacks authenticated media (`media.rs`
    L833–915); `get_media_preview` does the same (L669–700). Enforcing
    "authenticated only" needs your own `MediaFetcher`, set with
    `ClientBuilder::media_fetcher` (builder L201) or
    `Client::set_media_fetcher` (`client/mod.rs` L4477). No such fetcher
    is verified here; decide how its caches are keyed per account.
23. **MAS may name the device from the browser.** After an OAuth login
    the authorization server may have stored a device name derived from
    the browser and OS. `client.rename_device(device_id, name)`
    (`client/mod.rs` L3549) can only overwrite it, and an empty string
    is stored and returned to key queries, which is itself distinctive.
    Synapse stores no name (NULL) when login sends none, and no later
    rename restores NULL. Whether a rename after OAuth sticks on
    MAS-backed servers is untested. Do not write a "clearing" call on
    assumption. If the user typed a name, `rename_device` sets it.
24. **Room version 12 room IDs carry no server name** (MSC4291, spec
    v1.16). Never derive a server from a room ID; use `via` from
    `m.space.child`, permalinks, or `Room::route()` (`room/mod.rs`
    L3506).
25. **v12 creators' power comes from `m.room.create`** (sender plus
    `additional_creators`, MSC4289), not from `m.room.power_levels`. Use
    `Room::power_levels()`, which folds in `creators()` and the room
    version rules (`matrix-sdk-base/src/room/mod.rs` L174, L420), never
    the raw content.
26. **ruma's unknown events keep only their type.** The payload is only
    in `EventTimelineItem::original_json()` / `latest_json()`
    (`timeline/event_item/mod.rs` L516, L533), so copy it into the row
    type you hand to renderers. Both return `None` for a local echo.
    Whether an encrypted item's JSON is the decrypted event or the
    `m.room.encrypted` envelope is untested.
27. **ruma features unify across the graph.** matrix-sdk already enables
    many `unstable-msc*` features. Never rely on one being off, and give
    every match on a ruma `#[non_exhaustive]` enum a wildcard arm.
28. **matrix-sdk ships breaking releases every 2–3 months**: 0.18.0 on
    2026-06-02, 0.19.1 on 2026-09-18, 0.20.0 on 2026-11-25
    ([crates.io versions](https://crates.io/crates/matrix-sdk/versions),
    checked 2026-11-28). On a bump, re-read each API this skill names,
    read the
    [changelog](https://github.com/matrix-org/matrix-rust-sdk/blob/main/crates/matrix-sdk/CHANGELOG.md),
    and update the project's notes in the same change.
29. **`MockClientBuilder` tests the SDK, not your constructor.** It
    builds with `Client::builder().homeserver_url(..)`, retries off,
    in-memory stores, preset server versions, no `.http_client(..)`, and
    a restored mock session (`matrix-sdk/src/test_utils/client.rs`
    L41–56, L130–141). `on_builder` cannot make it equal to the
    project's constructor. Point the constructor at `server.uri()`
    instead and mount `mock_versions().with_simplified_sliding_sync()`:
    the `.well-known` 404 falls through to the `/versions` check
    (`client/builder/homeserver_config.rs` L163–185). The exception is
    end-to-end-encryption scenarios: the encryption mocks map a bearer
    token to a user only for clients built with
    `client_builder_for_crypto_end_to_end`, which registers a
    `TOKEN_<n>` mapping and returns a `MockClientBuilder`; any other
    token hits an `expect` (`src/test_utils/mocks/encryption.rs`, read
    2026-11-29). Those scenarios use `MockClientBuilder` clients, and
    the same scenarios need a second run through the real constructor
    against a local homeserver. Whether restoring the registered token
    into a client from the project's constructor closes the gap is
    untested.
30. **Imported keys go to the target's backup.** `import_room_keys`
    passes no backup version, leaves them `backed_up = false` and calls
    `maybe_trigger_backup()` (`encryption/mod.rs` L1946), so a key copy
    uploads every copied session to the target's backup whenever the
    target has backups on, and the target's homeserver learns session
    IDs the source's homeserver also holds (read from source, untested
    against a server). No public call suppresses it or deletes an
    imported session afterwards, so a copy cannot be revoked.
31. **Some aggregations are missing.** matrix-sdk-ui 0.20 aggregates
    only the unstable `org.matrix.msc3381.poll.*` events; stable
    `m.poll.start` becomes `MsgLikeKind::Other`, so a client that wants
    aggregated polls sends the unstable identifiers or aggregates stable
    responses itself. Edits of custom types are never aggregated, and
    whether reactions are aggregated onto `Other` items is untested.
32. **`ClientMetadata` must never set `logo_uri`.**
    `ClientMetadata::new` leaves `logo_uri`, `policy_uri` and `tos_uri`
    as `None` (`matrix-sdk/src/authentication/oauth/registration.rs`
    L133–147), but the fields are public, so nothing stops code from
    assigning one. MAS's consent page renders `logo_uri` as an `<img>`
    in the user's system browser (MAS `main`, read 2026-11-28)
    ([consent.html](https://github.com/element-hq/matrix-authentication-service/blob/main/templates/pages/consent.html)),
    and MAS's policy requires it to be on the `client_uri` host
    ([client_registration.rego](https://github.com/element-hq/matrix-authentication-service/blob/main/policies/client_registration/client_registration.rego)).
    So the client's project host sees each user's real address and
    browser User-Agent at every OAuth login, outside any proxy or Tor.
    Keep the metadata to the minimum the server accepts, with
    `policy_uri` or `tos_uri` only if a server requires one.
33. **A client-specific name on the wire fingerprints its users.** Few
    people run a given small client, so its name in a request header or
    User-Agent, a device display name (including generated ones), an
    OAuth client metadata field, an event type, an account-data type, a
    state key or any other unstable identifier singles a user out to a
    homeserver operator, an authorization server or a Tor exit. A
    privacy-focused client sends none of these by default; a feature
    that needs a namespaced identifier (settings sync in account data,
    for example) is off by default and says, when turned on, that the
    homeserver will learn the client's name. The OAuth registration
    necessarily describes the client (`client_uri` is required in spec
    v1.19) and stays a residual fingerprint. Local file, directory,
    keyring and log names may carry the name, because they stay on the
    machine. Privacy defaults (private receipts, typing off, presence
    offline) may themselves make a client stand out among SDK clients.
