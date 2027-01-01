---
name: matrix-sdk
description: >-
  Write or review Rust code that talks to Matrix through matrix-rust-sdk
  (matrix-sdk, matrix-sdk-ui, matrix-sdk-base) and ruma. Use for code that
  creates, builds, restores or drives a matrix_sdk::Client or ClientBuilder;
  login, OAuth and session persistence; SyncService, sliding sync and
  RoomListService; timelines, threads, spaces and receipts; the send queue
  and media; encryption, cross-signing, verification, recovery, key backup,
  key export and import; custom event types and MSCs with ruma, /versions
  and capability gating; Matrix spec or MSC questions; reqwest, proxy, SOCKS
  and Tor transport for Matrix; multi-account clients; and MatrixMockServer
  tests. Facts were checked at matrix-sdk 0.20.0, with what 0.21.0 changed, and
  ruma 0.18.0. Not for UI rendering or widget code, Matrix servers, or Matrix
  clients in languages other than Rust.
---

# matrix-sdk

SDK facts here were read in the source at tag `matrix-sdk-0.20.0`
(matrix-sdk, matrix-sdk-ui and matrix-sdk-base 0.20.0, ruma 0.18.0,
reqwest 0.13.5) on 2026-11-28; the references give file paths and line
numbers for that tag. Code in this skill and its references is adapted
from the cited source and has **not been compiled**.

**0.21.0** (2026-12-17) was compared with that source on 2027-01-01.
Line numbers moved in the files it changed. None of the gotchas below
was found changed; what differs is:

- Its own HTTP client sends HTTP/2 pings, and a client passed with
  `http_client` sends none by itself (gotcha 1;
  [transport-and-tor.md](references/transport-and-tor.md)).
- `OAuth::login_with_device_code` is public
  ([client-and-sync.md](references/client-and-sync.md)).
- `Recovery::reset_identity` deletes the backup only after the server
  took the new keys, and `CrossSigningResetHandle::auth` returns `false`
  where that call reset nothing.
- `Room::room_member_updates_sender` reports members under sliding sync
  too, with
  `RoomMembersUpdate::Partial { user_ids, power_levels_changed }`.
- `MediaFetcher`'s methods take a `progress` argument;
  `SlidingSyncMode::Selective` has one `range`; dehydrated devices need
  the feature `unstable-msc3814`.
- A room that was forgotten can be joined again without an error of the
  event cache, which in 0.20 stopped the sync.
- New databases shrink when data is deleted; older ones only after
  `SqliteStoreConfig::convert_to_incremental_auto_vacuum(true)`, which
  takes no lock and goes on when the build is dropped: two builds of one
  directory at once can lose the database (read, not seen).

## First move

1. **Read the project's own rules first.** Read its `AGENTS.md` or
   `CLAUDE.md`, its design documents for accounts, encryption, privacy,
   transport and features, and its list of open questions if it keeps
   one.
   **Project conventions override every recommendation in this skill.**
   Where a project rule contradicts a gotcha below, follow the project
   and say what the gotcha shows; never weaken the gotcha to make the
   two agree.
2. **Read the locked versions and the locked source.** Check
   `Cargo.lock` for `matrix-sdk`, `matrix-sdk-ui`, `matrix-sdk-base`,
   `ruma` and `reqwest` (`cargo tree -i matrix-sdk` shows who pulls it
   in), then read the API you are about to call in
   `~/.cargo/registry/src/*/<crate>-<version>/` or on
   [docs.rs](https://docs.rs/matrix-sdk) for that version. Without a
   lockfile, read the tag on
   [GitHub](https://github.com/matrix-org/matrix-rust-sdk). If the
   locked version is neither 0.20 nor 0.21, treat every line number and
   default in this skill as unverified until you re-read it.
3. **Check spec and MSC facts at the source.** Spec versions and text on
   [spec.matrix.org](https://spec.matrix.org/latest/), MSC state in
   [matrix-spec-proposals](https://github.com/matrix-org/matrix-spec-proposals).
   A merged MSC may not be in a released spec version. Do not state a
   spec version, MSC state or identifier from memory.
4. **Record unknowns.** A behaviour marked untested here is not settled.
   Put it in the project's open-question list (or ask) and write a test
   before designing around it.

## Recommended structure

Defaults for a project that has no opinion. Each is general practice for
Matrix clients, and stricter where privacy matters.

- **One `Client` per account.** Each has its own store directory, cache
  path, random store key and `reqwest::Client`. Nothing crosses
  accounts: no shared HTTP client, store, media cache, image cache,
  event-handler state or task. If the project builds Clients in one
  function, never call `Client::builder()` anywhere else.
- **One owner per `Client`.** A long-lived task (an actor) owns the
  `Client`, `SyncService`, `RoomListService`, open `Timeline`s,
  `SpaceService` and `ThreadListService`. The UI sends commands and
  receives `eyeball-im` `VectorDiff` streams and status values. Convert
  each `TimelineItem` into a type the project owns before it reaches the
  UI: `TimelineItem::new` is `pub(crate)`, so views written against SDK
  items cannot be tested with fakes. Never await a tokio future on a
  non-tokio UI executor.
- **Keep decisions out of async glue.** Async code keeps every `.await`,
  task, timeout and SDK call; the logic between two awaits is a
  synchronous step function from (converted SDK value, state) to (next
  state, actions). If the project keeps a pure or verified core, put
  there every decision computable over plain data: whether a key may
  move between accounts, the send-as check, which account sends a
  receipt or typing notice, feature gate evaluation, notification
  content, room-list order, the state after
  `SessionChange::UnknownToken`, and whether a request may leave and by
  which route. Where the answer authorizes something, return a
  capability token that the side-effect path takes by value, so no path
  skips the check.
- **One HTTP client constructor.** If the project routes all HTTP
  clients through one constructor, never build a `reqwest::Client`
  elsewhere. Pass it with `ClientBuilder::http_client(..)` and set
  proxy, User-Agent and TLS on the reqwest builder (gotchas 1–4). Every
  client gets exactly one `Proxy::all` or `.no_proxy()`; never take a
  proxy from the environment or the OS implicitly.
- **Sliding sync by discovery.** `VersionBuilder::Discover`, and a
  "server not supported" state when it fails (gotcha 6), unless the
  project keeps a `/v3/sync` fallback.
- **Privacy defaults before the first sync** for any client that cares
  about metadata: `set_presence(PresenceState::Offline, None, false)`
  after *every* `build()`; `ReceiptType::ReadPrivate` unless the user
  chose public receipts; no typing notices unless enabled; no URL
  previews (`Media::get_media_preview`) in encrypted rooms, which the
  spec says clients should consider avoiding, and none elsewhere unless
  the user turned them on; media only through the account's own
  `Client`, on authenticated endpoints, handed to the UI as bytes, never
  as a URL.
- **No device display name by default.** Device names are publicly
  visible
  ([spec v1.19, device management](https://spec.matrix.org/v1.19/client-server-api/#device-management)).
  Send one only when the user typed or chose it after that warning.
- **Accounts act independently.** Never fan one action out to several
  accounts at the same moment (sync start, `/versions`, a space
  hierarchy, receipts): simultaneous requests link the accounts for a
  server operator or network observer.
- **Tests drive the project's real constructor** against
  `MatrixMockServer` (gotcha 29). Fixtures use synthetic identifiers on
  reserved domains (`example.org`, `.test`), never a real account.

## Gotchas

Each defeats a reasonable assumption. The evidence, with source paths
and line numbers at `matrix-sdk-0.20.0`, is in
[references/gotchas.md](references/gotchas.md); read the entry before
relying on one.

1. `ClientBuilder::http_client` disables the builder's proxy, user-agent
   and TLS settings. Set them on the reqwest builder. The SDK's own
   User-Agent is the literal `matrix-rust-sdk` with no exported
   constant, reqwest sends none by default, and the SDK's own client
   sets TLS 1.2 minimum.
2. `ClientBuilder::proxy` calls `Proxy::all` despite documenting "only
   HTTP proxies". Only `socks5h://` resolves names at the proxy;
   `socks5://` resolves locally and leaks DNS.
3. reqwest adds the system proxy (environment, OS) unless the builder
   calls `.proxy(..)` or `.no_proxy()`.
4. `Client::builder()` without `.http_client(..)` builds its own client
   with UA `matrix-rust-sdk` and the system proxy.
5. `RequestConfig::timeout` applies to a custom client, `read_timeout`
   does not, and media downloads use `Duration::MAX` (read from source,
   untested).
6. The builder default is `VersionBuilder::Unstable`; `Discover` against
   a server without MSC4186 fails in `build()` with
   `ClientBuildError::SlidingSyncVersion`.
7. `build()` uses the network (discovery, `/versions`), so an offline
   restore with `Discover` fails.
8. Presence resets to `Online` on every `build()`;
   `set_presence(.., false)` only sets the default.
9. Receipts and typing are call-site rules: `mark_as_read` sends the
   type you pass, `typing_notice` sends.
10. `TimelineBuilder::new` tracks no receipts and shows threaded replies
    inline; `RoomExt::timeline_builder` tracks all. Choose both
    explicitly.
11. `default_event_filter` drops unknown message-like types and
    `msgtype`s; compose your filter with it, or custom events never
    reach a renderer.
12. `Timeline::send` takes only `AnyMessageLikeEventContent`; custom
    types use `RoomSendQueue::send_raw(content, event_type)`, whose
    argument order is the reverse of `Room::send_raw`.
13. The send queue disables itself after repeated failures; watch
    `subscribe_errors()` and call `set_enabled(true)`.
14. `sqlite_store(path, passphrase)` runs the KDF on every open; use
    `sqlite_store_with_config_and_cache_path` with a random key.
15. Store file names are fixed per directory, so two accounts in one
    directory share a store. Never do it.
16. Crypto defaults are lax (`AllDevices`, `Untrusted`); prefer
    `IdentityBasedStrategy` and `CrossSignedOrLegacy` from
    `matrix_sdk_base::crypto` (matrix-sdk does not re-export them),
    fixed at build.
17. File-imported keys stay `AuthenticityNotGuaranteed` forever; never
    hide the shield.
18. `m.forwarded_room_key` across users is rejected both ways.
19. MSC4268 history sharing runs inside `invite_user_by_id`, and its
    error aborts the invite.
20. `OlmMachine` is `pub(crate)`; key copies go through
    `export_room_keys` with a predicate, and `import_room_keys`.
21. Sessions are not persisted for you: store the session payload
    securely on login and on every `TokensRefreshed`.
22. `DefaultMediaFetcher` and `get_media_preview` fall back to
    unauthenticated `/v3` media; "authenticated only" needs your own
    `MediaFetcher`.
23. MAS may name the device from the browser, and no call is known to
    clear a device name: `""` is stored and returned to key queries.
24. Room version 12 room IDs carry no server name; never derive a server
    from a room ID.
25. v12 creators' power comes from `m.room.create`; use
    `Room::power_levels()`, never the raw content.
26. Unknown events keep only their type; copy `original_json()` or
    `latest_json()` into your own row type.
27. ruma features unify across the graph; give every match on a
    `#[non_exhaustive]` enum a wildcard arm.
28. matrix-sdk breaks every 2–3 months; on a bump, re-read each API this
    skill names.
29. `MockClientBuilder` tests the SDK, not your constructor; point your
    constructor at `server.uri()`, except in the encryption-mock
    scenarios.
30. Imported keys go to the target's key backup, and nothing suppresses
    or deletes them.
31. matrix-sdk-ui aggregates only unstable polls and never edits of
    custom types; reactions on `Other` items are untested.
32. Never set `ClientMetadata::logo_uri`: MAS's consent page fetches it
    in the user's browser, outside any proxy.
33. A client-specific name on the wire (User-Agent, device name, OAuth
    metadata, custom event or account-data type) singles out the users
    of a small client.

## Review checklist

- [ ] Every `matrix_sdk::Client` gets `.http_client(..)` from the
      project's constructor; no `ClientBuilder::proxy`, no
      `ClientBuilder::user_agent`.
- [ ] Every `reqwest::Client` has exactly one `Proxy::all` (with
      `socks5h://` for SOCKS) or `.no_proxy()`, and `.referer(false)`.
- [ ] Store: own directory per account, `SqliteStoreConfig::key` with a
      random key, never `passphrase` on a hot path.
- [ ] `VersionBuilder` chosen explicitly; the `SlidingSyncVersion` error
      handled as "server not supported".
- [ ] Presence set after every build, before `SyncService::start`.
- [ ] Recipient strategy and sender trust set explicitly.
- [ ] Session payload persisted on login and every `TokensRefreshed`;
      `UnknownToken` handled; `restore_session` called once per Client.
- [ ] Timeline focus, receipt tracking and event filter set explicitly;
      receipt type chosen at the call site.
- [ ] Every match on a ruma `#[non_exhaustive]` enum has a wildcard arm.
- [ ] Send-queue errors watched and the queue re-enabled.
- [ ] Tests build through the project's constructor against
      `MatrixMockServer`, with synthetic identifiers.

## References

Read only the file the task needs. Each is self-contained; a sibling it
names is also listed here.

- [references/gotchas.md](references/gotchas.md): read before relying on
  a gotcha above, or when a review finding cites one; it holds the
  source evidence for each.
- [references/client-and-sync.md](references/client-and-sync.md): read
  when the task builds, restores or removes a Client; sets store, HTTP
  client, threading, share-history, decryption or recipient settings;
  runs discovery before an account exists; handles login, OAuth, OAuth
  client metadata or session persistence; drives `SyncService`,
  `RoomListService` or offline mode; uses the send queue; or writes a
  mock-server test.
- [references/timeline-threads-spaces.md](references/timeline-threads-spaces.md):
  read when the task opens a timeline or chooses a `TimelineFocus` or
  event filter; converts items and `VectorDiff`s for the UI; paginates;
  sends, edits, reacts or redacts from a timeline; sends receipts; or
  touches the thread list, thread subscriptions, `SpaceService` or
  `SpaceRoomList`.
- [references/encryption.md](references/encryption.md): read when the
  task touches cross-signing, recovery, key backup, verification flows,
  shields, MSC4268 history sharing on invite, or key export and import
  between two local accounts.
- [references/custom-events-and-mscs.md](references/custom-events-and-mscs.md):
  read when the task implements an MSC or a custom event type, uses
  `#[derive(EventContent)]` or ruma `unstable-*` features, sends or
  receives custom events, or gates a feature on `/versions`,
  `unstable_features` or `/capabilities`.
- [references/transport-and-tor.md](references/transport-and-tor.md):
  read when the task writes or reviews the HTTP client constructor,
  proxy or network policies, `socks5h` credentials and Tor isolation,
  timeouts, redirects for authenticated media, reqwest or rustls
  features, or transport tests.
