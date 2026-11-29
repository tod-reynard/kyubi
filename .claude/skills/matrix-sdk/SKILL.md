---
name: matrix-sdk
description: >-
  Write or review kyubi code that talks to Matrix through matrix-rust-sdk 0.20
  and ruma 0.18, in kyubi-matrix, kyubi-net and kyubi-feature-* crates. Use
  for code that creates, builds, restores or drives a matrix_sdk::Client or
  ClientBuilder; login, OAuth and sessions; SyncService, sliding sync and
  RoomListService; timelines, threads, spaces and receipts; sending and the
  send queue; media; encryption, cross-signing, verification, recovery, key
  backup and key sharing between local accounts; custom events and MSCs with
  ruma, /versions and capability gating; Matrix spec or MSC questions; and
  HTTP, proxy and Tor transport for Matrix. Not for GPUI views, actions or
  rendering (use the gpui skill) or Verus specs and proofs (use the verus
  skill).
---

# matrix-sdk in kyubi

kyubi talks to Matrix only through matrix-sdk 0.20, matrix-sdk-ui 0.20
and ruma 0.18 ([D4](../../../docs/architecture.md#decision-records)).
The repository is design-only, so every crate and function named
`kyubi_*` here is planned. SDK facts were read in the source at tag
`matrix-sdk-0.20.0` on 2026-11-28. Paths below are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`
and line numbers are for that tag. Code in the references is adapted
from the cited source and has **not been compiled**.

## First move

1. **Read the locked versions and the locked source.** Check
   `Cargo.lock` for `matrix-sdk`, `matrix-sdk-ui`, `matrix-sdk-base`,
   `ruma` and `reqwest`, then read the API you are about to call in
   `~/.cargo/registry/src/*/<crate>-<ver>/`. Until a lockfile exists,
   use [docs/dependencies.md](../../../docs/dependencies.md) and the
   `matrix-sdk-0.20.0` tag. If the locked version is not 0.20.0, treat
   every line number and default in this skill as unverified.
2. **Read the design rules for the area.**
   [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md) for
   building Clients, sessions, encryption and key sharing;
   [privacy-and-security.md](../../../docs/privacy-and-security.md) for
   transport, Tor and leak controls;
   [features-and-mscs.md](../../../docs/features-and-mscs.md) for
   feature modules, gates, the event filter, threads and spaces. Where
   this skill and those documents disagree, the documents decide.
3. **Check spec and MSC facts at the source.** Spec versions and text on
   [spec.matrix.org](https://spec.matrix.org/latest/), MSC state in
   [matrix-spec-proposals](https://github.com/matrix-org/matrix-spec-proposals).
   "Merged" MSCs may not be in a released spec version. Do not state a
   spec version, MSC state or identifier from memory.
4. **Check open questions.** Search
   [open-questions.md](../../../docs/open-questions.md) before designing
   around an unknown. A new unknown gets a Q-number there, not a guess
   in code.

## kyubi's Matrix rules

**Decisions go in `kyubi-core`, not in `kyubi-matrix`
([D15](../../../docs/architecture.md#decision-records)).** Anything
computable over plain data once its inputs are converted is a
`kyubi-core` function, inside `verus!`. For Matrix code that includes:

- the key-share decision, and which sessions its permit admits;
- the send-as check before every send;
- which account may send a receipt or typing notice;
- gate evaluation for a feature module, and which identifier its tier
  sends;
- whether a notification is shown, its content, and deduplication;
- room-list order, start delays and key-share trigger windows;
- whether a request may leave, and by which route
  ([D16](../../../docs/architecture.md#decision-records)).

`kyubi-matrix` and `kyubi-net` only gather the inputs (membership,
history visibility, `/versions`, resolved settings), convert them into
core types, call the core and carry out the answer. Where the answer
authorizes something, the core returns a capability token (the key-share
permit, the send permit) that the actor's export or send path takes by
value, so no code path skips the check. Shell code holds only what D15
lists: I/O and async orchestration, SDK and OS calls, wire-format
parsing, and conversion at the boundary. Logic Verus cannot reasonably
prove stays outside only under an exception class listed in
[verification.md](../../../docs/verification.md). A helper in
`kyubi-matrix` that decides something because it is quicker to write
there is a defect.

The other rules:

- **One `Client` per local account**
  ([D4](../../../docs/architecture.md#decision-records)). Each has its
  own store directory `<data>/accounts/<acct-id>/sdk/`, cache path,
  random store key
  ([D14](../../../docs/architecture.md#decision-records)), and its own
  `reqwest::Client` from `kyubi_net::make_http_client`. Clients are
  built in one place, `kyubi_matrix::account::build_client`, with the
  recipe in
  [accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#building-an-accounts-client).
- **Nothing crosses accounts** except Megolm room keys copied locally
  under a permit from the verified key-share policy
  ([D12](../../../docs/architecture.md#decision-records)). With
  matrix-sdk 0.20 the copy goes through an encrypted export file in the
  target's `keyshare/tmp/`
  ([Q15](../../../docs/open-questions.md#waiting-on-upstream)). No
  shared HTTP client, store, media cache, image cache, event-handler
  state or task. Never move keys between own accounts over Matrix (no
  to-device, no key requests).
- **Account actors own Clients.** The actor owns the `Client`,
  `SyncService`, `RoomListService`, open `Timeline`s, `SpaceService` and
  `ThreadListService`. The UI sends commands and receives `eyeball-im`
  `VectorDiff` streams and status values through `AccountHandle`
  ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
  Timeline items cross as **rows**: the actor converts each
  matrix-sdk-ui `TimelineItem` into a kyubi-owned `TimelineRow` and
  forwards `VectorDiff<TimelineRow>`s, because `TimelineItem::new` is
  `pub(crate)` and view tests need fakes. Views and renderers never see
  an SDK item. No tokio future is awaited on GPUI's executor.
- **Names and agent
  ([D7](../../../docs/architecture.md#decision-records)).** Device
  display name `kyubi` (or the user's choice) via
  `.initial_device_display_name(..)`; after any OAuth login,
  `rename_device` at once. User-Agent `kyubi`, set in `kyubi-net`. No
  MXID, room ID or server name in file, keyring, log or span names: use
  the `acct-id`.
- **Every egress path is inventoried
  ([D16](../../../docs/architecture.md#decision-records), decided).**
  Every request `kyubi-net` makes is first put to the `kyubi-core`
  egress decision and has a row in the
  [egress inventory](../../../docs/privacy-and-security.md#egress-inventory).
  Code that contacts any host other than the account's homeserver, or
  sends new content or metadata off the machine, passes the
  [third-party egress review](../../../docs/privacy-and-security.md#third-party-egress-review)
  before merge and adds its row. Two login paths are already in the
  inventory and are easy to get wrong in Matrix code (their routes are
  proposed):
  - The OAuth or SSO authorization page is opened by the system browser,
    outside kyubi and outside any proxy. For `tor` and `tor-external`
    accounts kyubi never opens it: it offers copy, a QR code and pasting
    the redirect back
    ([privacy-and-security.md](../../../docs/privacy-and-security.md#login-without-leaving-tor)).
    The `ClientMetadata` kyubi registers never sets `logo_uri`, because
    that page would fetch it (gotcha 32).
  - `.well-known` discovery for a server name the user typed, before the
    account exists, runs on submit, never per keystroke, through the
    `kyubi-net` client for the policy already chosen, and under `tor`
    and `tor-external` on a throwaway slot. After login the actor
    rebuilds the `Client` on the account's own slot
    ([privacy-and-security.md, Onboarding](../../../docs/privacy-and-security.md#network-policies)).
- **Privacy defaults before the first sync.** After *every* `build()`,
  call `client.set_presence(PresenceState::Offline, None, false)` before
  `SyncService::start`. Send receipts as `ReceiptType::ReadPrivate`
  unless `privacy.receipts.public` resolves true. Never call
  `typing_notice` unless `privacy.typing.send` is on. Receipts and
  typing go only from the account `kyubi-core` names for the focused
  panel, and no action fans out to several accounts at once
  ([D11](../../../docs/architecture.md#decision-records)).
- **No URL previews.** Never call `Media::get_media_preview` except at
  the one gated site
  [privacy-and-security.md](../../../docs/privacy-and-security.md#matrix-leak-controls)
  defines (`privacy.url_previews.server`, never in encrypted rooms).
- **Media only through the account's own `Client`** (`client.media()`),
  on authenticated endpoints (see gotcha 22). Bytes reach GPUI as
  `ImageSource::Image`, never as a URL.
- **Sliding sync by discovery**
  ([D13](../../../docs/architecture.md#decision-records)):
  `VersionBuilder::Discover`, and a "server not supported" state when it
  fails. No `/v3/sync` fallback
  ([Q7](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
- **Actor tests use kyubi's own constructor.** A `#[tokio::test]` of an
  account actor builds its `Client` with
  `kyubi_matrix::account::build_client`, pointed at matrix-sdk's
  `MatrixMockServer::uri()`, with a `direct` client from `kyubi-net`.
  `MockClientBuilder` (`server.client_builder()`) is only for tests of
  SDK behaviour in isolation (gotcha 29). How a plain-HTTP loopback test
  server passes the `.onion`-only `http://` check is
  [Q74](../../../docs/open-questions.md#settled-by-a-test-or-prototype);
  never weaken the check for a test.
- **Feature modules** reach Matrix only through `kyubi-matrix` and
  `kyubi-feature-api`, with the composed event filter and tiered
  identifiers of
  [features-and-mscs.md](../../../docs/features-and-mscs.md).

## Gotchas

Each one defeats a reasonable assumption. Source paths are relative to
the tag URL above.

1. **`http_client()` disables builder settings.**
   `ClientBuilder::http_client` is "mutually exclusive" with `proxy`,
   `user_agent`, `disable_ssl_verification` and the root-certificate
   options (`matrix-sdk/src/client/builder/mod.rs` L488–499). Set proxy,
   UA and TLS on the reqwest builder in `kyubi-net`, and keep
   `min_tls_version(TLS_1_2)`, which the SDK's own client sets
   (`matrix-sdk/src/http_client/native.rs` L247).
2. **`ClientBuilder::proxy` is documented "only HTTP proxies"** (builder
   L432) but calls `reqwest::Proxy::all(url)` (native.rs L271). kyubi
   never calls it. In any proxy URL, `socks5://` resolves names locally
   and leaks DNS; only `socks5h://` resolves at the proxy (reqwest
   0.13.5 `src/connect.rs` L540–541).
3. **reqwest adds the system proxy** (env vars, OS settings) unless the
   builder calls `.proxy(..)` or `.no_proxy()` (reqwest
   `src/async_impl/client.rs` L417, L1423–1440). A `direct` account's
   client calls `.no_proxy()`.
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
   ([Q41](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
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
   ([Q71](../../../docs/open-questions.md#settled-by-a-test-or-prototype);
   [client-and-sync.md](references/client-and-sync.md#what-the-builder-does-on-the-network)).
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
    ([architecture.md](../../../docs/architecture.md#crate-map)). They
    are fixed at build, so changing them rebuilds the Client.
17. **Imported keys stay `AuthenticityNotGuaranteed` forever.** File
    imports get `SenderData::legacy()` and `is_owner_of_session` returns
    false for them (`matrix-sdk-crypto/src/identities/device.rs`
    L187–212). Never hide or downgrade the shield. Whether they still
    decrypt under `CrossSignedOrLegacy` is
    [Q10](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
18. **`m.forwarded_room_key` across users is rejected** both ways
    (`matrix-sdk-crypto/src/gossiping/machine.rs` L749,
    `should_accept_forward` L1122).
19. **MSC4268 is on by default and runs inside `invite_user_by_id`**,
    before the invite request (`room/mod.rs` L2140–2148). An error from
    `share_room_history` (`room/shared_room_history.rs` L39) aborts the
    invite. It silently shares nothing without own cross-signing or when
    history visibility is `joined` or `invited`. What kyubi offers after
    a failed share is
    [Q70](../../../docs/open-questions.md#for-the-user).
20. **`OlmMachine` is `pub(crate)`** (`encryption/mod.rs` L637). Moving
    keys between own accounts is file-based:
    `export_room_keys(path, passphrase, predicate)` (L1866) and
    `import_room_keys(path, passphrase)` (L1927). The export predicate
    is the only filter, and it calls the permit's `admit`
    ([Q15](../../../docs/open-questions.md#waiting-on-upstream)).
21. **Sessions are not persisted for you.** Write the session to the
    keyring after login and on every `SessionChange::TokensRefreshed`
    from `subscribe_to_session_changes()` (`client/mod.rs` L190, L4055).
    `Client::session()` returns `AuthSession`, which is not serde;
    persist the `MatrixSession` or `OAuthSession` inside it (both derive
    `Serialize`; the OAuth one carries the client ID), tagged with its
    kind (`authentication/mod.rs` L190–199). `handle_refresh_tokens()`
    is off by default (builder L537).
22. **Media falls back to unauthenticated endpoints.**
    `DefaultMediaFetcher` uses the deprecated `/v3` media endpoints when
    the server's `/versions` lacks authenticated media (`media.rs`
    L833–915); `get_media_preview` does the same (L669–700). Enforcing
    "authenticated only", which
    [privacy-and-security.md](../../../docs/privacy-and-security.md#matrix-leak-controls)
    requires, needs a kyubi `MediaFetcher` set with
    `ClientBuilder::media_fetcher` (builder L201). That fetcher is
    proposed; its design is
    [Q73](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
23. **MAS may name the device from the browser.** Call
    `client.rename_device(device_id, name)` (`client/mod.rs` L3549)
    right after OAuth login (D7,
    [Q12](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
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
    [Q48](../../../docs/open-questions.md#settled-by-a-test-or-prototype).
27. **ruma features unify across the graph.** matrix-sdk already enables
    many `unstable-msc*` features. Never rely on one being off, and give
    every match on a ruma `#[non_exhaustive]` enum a wildcard arm.
28. **matrix-sdk ships breaking releases every 2–3 months**
    ([research/matrix-sdk.md](../../../docs/research/matrix-sdk.md)). On
    a bump, re-read each API this skill names, and update the skill in
    the same commit.
29. **`MockClientBuilder` tests the SDK, not kyubi.** It builds with
    `Client::builder().homeserver_url(..)`, retries off, in-memory
    stores, preset server versions, no `.http_client(..)`, and a
    restored mock session (`matrix-sdk/src/test_utils/client.rs` L41–56,
    L130–141). `on_builder` cannot make it equal to `build_client`.
    Point `build_client` at `server.uri()` instead and mount
    `mock_versions().with_simplified_sliding_sync()`: the `.well-known`
    404 falls through to the `/versions` check
    (`client/builder/homeserver_config.rs` L163–185).
30. **Imported keys go to the target's backup.** `import_room_keys`
    leaves them `backed_up = false` and calls `maybe_trigger_backup()`
    (`encryption/mod.rs` L1946), so a key share uploads every copied
    session to B's backup whenever B has backups on. No public call
    suppresses it
    ([Q9](../../../docs/open-questions.md#settled-by-a-test-or-prototype))
    or deletes an imported session afterwards
    ([Q61](../../../docs/open-questions.md#waiting-on-upstream)).
31. **Some aggregations are missing.** matrix-sdk-ui 0.20 aggregates
    only the unstable `org.matrix.msc3381.poll.*` events; stable
    `m.poll.start` becomes `MsgLikeKind::Other`
    ([Q63](../../../docs/open-questions.md#waiting-on-upstream)). Edits
    of custom types are never aggregated, and reactions on `Other` items
    are untested
    ([Q49](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
32. **`ClientMetadata` must never set `logo_uri`.**
    `ClientMetadata::new` leaves `logo_uri`, `policy_uri` and `tos_uri`
    as `None` (`matrix-sdk/src/authentication/oauth/registration.rs`
    L133–147), but the fields are public, so nothing stops code from
    assigning one. MAS's consent page renders `logo_uri` as an `<img>`
    in the user's browser, outside Tor, so kyubi's project host would
    see the user's real address and User-Agent at every OAuth login
    ([research/privacy-fingerprinting.md](../../../docs/research/privacy-fingerprinting.md#ip-leak-oauth-logo_uri-is-fetched-by-the-system-browser-outside-tor)).
    The rule is **proposed** in
    [privacy-and-security.md, Login without leaving Tor](../../../docs/privacy-and-security.md#login-without-leaving-tor).
    Set `policy_uri` or `tos_uri` only for a real document on the
    `client_uri` host, and keep the metadata byte-identical across
    installs (also proposed,
    [OAuth client metadata](../../../docs/privacy-and-security.md#oauth-client-metadata)).

## References

Load the one that matches the task. Each is self-contained.

- [references/client-and-sync.md](references/client-and-sync.md):
  building, restoring or removing a Client; store, HTTP client,
  threading, share-history, decryption and recipient settings; discovery
  before an account exists; sessions and OAuth client metadata;
  `SyncService`, `RoomListService`, offline mode; the send queue;
  mock-server tests of an actor.
- [references/timeline-threads-spaces.md](references/timeline-threads-spaces.md):
  opening a timeline, `TimelineFocus`, event filters, items and
  `VectorDiff`s, converting items into `TimelineRow`s, sending from a
  timeline, receipts, the thread list and subscriptions, `SpaceService`
  and `SpaceRoomList`.
- [references/encryption.md](references/encryption.md): cross-signing,
  recovery, key backup, verification flows, shields, key export and
  import, MSC4268.
- [references/custom-events-and-mscs.md](references/custom-events-and-mscs.md):
  a new MSC or custom event type, `#[derive(EventContent)]`, ruma
  `unstable-*` features, sending and receiving custom events, gating on
  `/versions`, `unstable_features` and `/capabilities`.
- [references/transport-and-tor.md](references/transport-and-tor.md):
  `kyubi-net`'s constructor, network policies, `socks5h` with
  per-account credentials, timeouts, redirects for authenticated media,
  transport tests.

Related skills: `rust` for house style, errors, async and tests; `gpui`
for anything rendered; `verus` for `kyubi-core` and `kyubi-socks`.
