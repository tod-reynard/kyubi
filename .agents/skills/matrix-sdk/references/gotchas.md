# Gotchas, in full

Each one defeats a reasonable assumption. SKILL.md lists them by number
with one line each; this file holds the evidence. SDK facts were read in
the source at tag `matrix-sdk-0.20.0` on 2026-11-28, and source paths
are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`,
with line numbers for that tag. Keep the numbers in step with SKILL.md.

1. **`http_client()` disables builder settings.**
   `ClientBuilder::http_client` is "mutually exclusive" with `proxy`,
   `user_agent`, `disable_ssl_verification` and the root-certificate
   options (`matrix-sdk/src/client/builder/mod.rs` L488–499). Set proxy,
   UA and TLS on the reqwest builder in `kyubi-net`. The UA is
   `matrix-rust-sdk`, the literal the SDK's own client falls back to
   (`matrix-sdk/src/http_client/native.rs` L242), because D23 has kyubi
   send exactly the SDK default. The SDK exports no constant for it, so
   `kyubi-net` holds it as `SDK_DEFAULT_USER_AGENT`, and a test compares
   that with the literal in the pinned SDK source, failing when an SDK
   bump changes the default. Keep `min_tls_version(TLS_1_2)`, which the
   SDK's own client sets (L247).
2. **`ClientBuilder::proxy` is documented "only HTTP proxies"** (builder
   L432) but calls `reqwest::Proxy::all(url)` (native.rs L271). kyubi
   never calls it. In any proxy URL, `socks5://` resolves names locally
   and leaks DNS; only `socks5h://` resolves at the proxy (reqwest
   0.13.5 `src/connect.rs` L540–541).
3. **reqwest adds the system proxy** (env vars, OS settings) unless the
   builder calls `.proxy(..)` or `.no_proxy()` (reqwest
   `src/async_impl/client.rs` L417, L1423–1440). Under
   [D20](../../../../docs/architecture.md#decision-records) (decided)
   every client gets exactly one `Proxy::all` or `.no_proxy()`: a
   `direct` account's client calls `.no_proxy()`, and nothing reads a
   proxy from the environment or the OS.
4. **`Client::builder()` without `.http_client(..)`** builds its own
   reqwest client with UA `matrix-rust-sdk` and the system proxy
   (native.rs L241–272).
5. **Timeouts with a custom client.** Q41 is partly answered from source
   (2026-11-28, untested): `RequestConfig::timeout` (default 30 s,
   `http_client/mod.rs` L51) is applied per request, also to a custom
   client (native.rs L319); `RequestConfig::read_timeout` reaches only
   SDK-built clients (builder L709–713); media downloads use
   `Duration::MAX` (`media.rs` L822–828). A test still has to confirm
   it, and the Tor timeout values are not chosen
   ([Q41](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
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
   An offline restore with `Discover` fails. How kyubi restores offline
   is open
   ([Q71](../../../../docs/open-questions.md#settled-by-a-test-or-prototype);
   [client-and-sync.md](client-and-sync.md#what-the-builder-does-on-the-network)).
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
    (`timeline/controller/mod.rs` L293). Compose it as
    features-and-mscs.md says, or custom events never reach a renderer.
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
    (`matrix-sdk-sqlite/src/lib.rs` L147, L210).
15. **Four fixed file names per directory**: `matrix-sdk-state.sqlite3`,
    `-crypto`, `-event-cache`, `-media` (`state_store.rs` L79,
    `crypto_store.rs` L69, `event_cache_store.rs` L73, `media_store.rs`
    L69). Two accounts sharing a directory share a store. Never do it.
16. **Crypto defaults are lax.** `CollectStrategy::AllDevices` is
    `#[default]`
    (`matrix-sdk-crypto/src/session_manager/group_sessions/share_strategy.rs`
    L52) and the builder sets `TrustRequirement::Untrusted` (builder
    L177–179). kyubi uses `IdentityBasedStrategy` and
    `CrossSignedOrLegacy`. These types are imported from
    `matrix_sdk_base::crypto`; matrix-sdk does not re-export them, which
    is why the crate map lists `matrix-sdk-base` as a direct dependency
    of `kyubi-matrix`
    ([architecture.md](../../../../docs/architecture.md#crate-map)).
    They are fixed at build, so changing them rebuilds the Client.
17. **Imported keys stay `AuthenticityNotGuaranteed` forever.** File
    imports get `SenderData::legacy()` and `is_owner_of_session` returns
    false for them (`matrix-sdk-crypto/src/identities/device.rs`
    L187–212). Never hide or downgrade the shield. Whether they still
    decrypt under `CrossSignedOrLegacy` is
    [Q10](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
18. **`m.forwarded_room_key` across users is rejected** both ways
    (`matrix-sdk-crypto/src/gossiping/machine.rs` L749,
    `should_accept_forward` L1122).
19. **MSC4268 is on by default and runs inside `invite_user_by_id`**,
    before the invite request (`room/mod.rs` L2140–2148). An error from
    `share_room_history` (`room/shared_room_history.rs` L39) aborts the
    invite. It silently shares nothing without own cross-signing or when
    history visibility is `joined` or `invited`. What kyubi offers after
    a failed share is
    [Q70](../../../../docs/open-questions.md#for-the-user).
20. **`OlmMachine` is `pub(crate)`** (`encryption/mod.rs` L637). Moving
    keys between own accounts is file-based:
    `export_room_keys(path, passphrase, predicate)` (L1866) and
    `import_room_keys(path, passphrase)` (L1927). The export predicate
    is the only filter, and it calls the permit's `admit`
    ([Q15](../../../../docs/open-questions.md#waiting-on-upstream)).
21. **Sessions are not persisted for you.** Write the session to the
    keyring after login and on every `SessionChange::TokensRefreshed`
    from `subscribe_to_session_changes()` (`client/mod.rs` L190, L4055).
    `Client::session()` returns `AuthSession`, which is not serde;
    persist the `MatrixSession` or `OAuthSession` inside it (both derive
    `Serialize`; the OAuth one carries the client ID), tagged with its
    kind (`authentication/mod.rs` L190–199). `handle_refresh_tokens()`
    is off by default (builder L537). On `SessionChange::UnknownToken`
    the next account state is a `kyubi-core` decision, not the actor's:
    [accounts-and-crypto.md, Token refresh and server-side sign-out](../../../../docs/accounts-and-crypto.md#token-refresh-and-server-side-sign-out)
    defines it (proposed).
22. **Media falls back to unauthenticated endpoints.**
    `DefaultMediaFetcher` uses the deprecated `/v3` media endpoints when
    the server's `/versions` lacks authenticated media (`media.rs`
    L833–915); `get_media_preview` does the same (L669–700). Enforcing
    "authenticated only", which
    [privacy-and-security.md](../../../../docs/privacy-and-security.md#matrix-leak-controls)
    requires, needs a kyubi `MediaFetcher` set with
    `ClientBuilder::media_fetcher` (builder L201). That fetcher is
    proposed; its design is
    [Q73](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
23. **MAS may name the device from the browser.** D23 has kyubi send no
    device name, so right after OAuth login it clears the name MAS
    derived, where the server allows that. Whether any call clears it is
    [Q12](../../../../docs/open-questions.md#settled-by-a-test-or-prototype):
    `client.rename_device(device_id, name)` (`client/mod.rs` L3549) can
    only overwrite it, and an empty string is stored and returned to key
    queries, which is itself distinctive
    ([privacy-and-security.md](../../../../docs/privacy-and-security.md#user-agent-and-device-display-names)).
    Do not write a clearing call until Q12 is answered. If the user
    typed a name, `rename_device` sets it.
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
    (`timeline/event_item/mod.rs` L516, L533), so the actor copies it
    into the `TimelineRow`. Both return `None` for a local echo, and
    whether an encrypted item's JSON is the decrypted event is
    [Q48](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
27. **ruma features unify across the graph.** matrix-sdk already enables
    many `unstable-msc*` features. Never rely on one being off, and give
    every match on a ruma `#[non_exhaustive]` enum a wildcard arm.
28. **matrix-sdk ships breaking releases every 2–3 months**
    ([research/matrix-sdk.md](../../../../docs/research/matrix-sdk.md)).
    On a bump, re-read each API this skill names, and update the skill
    in the same commit.
29. **`MockClientBuilder` tests the SDK, not kyubi.** It builds with
    `Client::builder().homeserver_url(..)`, retries off, in-memory
    stores, preset server versions, no `.http_client(..)`, and a
    restored mock session (`matrix-sdk/src/test_utils/client.rs` L41–56,
    L130–141). `on_builder` cannot make it equal to `build_client`.
    Point `build_client` at `server.uri()` instead and mount
    `mock_versions().with_simplified_sliding_sync()`: the `.well-known`
    404 falls through to the `/versions` check
    (`client/builder/homeserver_config.rs` L163–185). The exception is
    the T0 E2EE scenarios: the encryption mocks know only tokens that
    `client_builder_for_crypto_end_to_end` registered, so those use
    `MockClientBuilder` clients and run through `build_client` in T1a
    ([Q99](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
30. **Imported keys go to the target's backup.** `import_room_keys`
    leaves them `backed_up = false` and calls `maybe_trigger_backup()`
    (`encryption/mod.rs` L1946), so a key share uploads every copied
    session to B's backup whenever B has backups on. No public call
    suppresses it
    ([Q9](../../../../docs/open-questions.md#settled-by-a-test-or-prototype))
    or deletes an imported session afterwards
    ([Q61](../../../../docs/open-questions.md#waiting-on-upstream)).
31. **Some aggregations are missing.** matrix-sdk-ui 0.20 aggregates
    only the unstable `org.matrix.msc3381.poll.*` events; stable
    `m.poll.start` becomes `MsgLikeKind::Other`
    ([Q63](../../../../docs/open-questions.md#waiting-on-upstream)).
    Edits of custom types are never aggregated, and reactions on `Other`
    items are untested
    ([Q49](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
32. **`ClientMetadata` must never set `logo_uri`.**
    `ClientMetadata::new` leaves `logo_uri`, `policy_uri` and `tos_uri`
    as `None` (`matrix-sdk/src/authentication/oauth/registration.rs`
    L133–147), but the fields are public, so nothing stops code from
    assigning one. MAS's consent page renders `logo_uri` as an `<img>`
    in the user's browser, outside Tor, so kyubi's project host would
    see the user's real address and User-Agent at every OAuth login
    ([research/privacy-fingerprinting.md](../../../../docs/research/privacy-fingerprinting.md#ip-leak-oauth-logo_uri-is-fetched-by-the-system-browser-outside-tor)).
    The rule is **accepted** in D23, which also limits the metadata to
    the minimum the server accepts, with `policy_uri` or `tos_uri` only
    if a server requires one
    ([privacy-and-security.md, Login without leaving Tor](../../../../docs/privacy-and-security.md#login-without-leaving-tor)).
    Keeping the metadata byte-identical across installs is still
    **proposed**
    ([OAuth client metadata](../../../../docs/privacy-and-security.md#oauth-client-metadata)).
33. **Nothing that leaves the machine may name kyubi.** D23 (accepted)
    has kyubi pass for a plain matrix-rust-sdk client, because few
    people run kyubi and its name singles a user out to a homeserver
    operator, an authorization server or a Tor exit. Never put "kyubi"
    in a request header or User-Agent, a device display name (including
    generated ones), an OAuth client metadata field, an event type, an
    account-data type, a state key or any other unstable identifier. No
    such identifier is sent by default. A feature that needs one, such
    as settings sync with its namespaced account data
    ([Q18](../../../../docs/open-questions.md#for-the-user)), is off by
    default and says in the UI, when turned on, that the homeserver will
    learn the client's name. The OAuth registration necessarily
    describes the client and is a residual fingerprint with its own row
    in the
    [egress inventory](../../../../docs/privacy-and-security.md#egress-inventory).
    Local file, directory, keyring and log names, and crate names, may
    say kyubi, because they stay on the machine. Kyubi's privacy
    defaults (private receipts, typing off, presence offline) may make
    it stand out among SDK clients; D23 lets privacy win there.
