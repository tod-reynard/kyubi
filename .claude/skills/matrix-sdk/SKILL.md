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
  HTTP, proxy and Tor transport for Matrix; actor step functions; mock-server
  and harness-homeserver tests. Not for GPUI views, actions or
  rendering (use the gpui skill) or Verus specs and proofs (use the verus
  skill).
---

# matrix-sdk in kyubi

kyubi talks to Matrix only through matrix-sdk 0.20, matrix-sdk-ui 0.20
and ruma 0.18 ([D4](../../../docs/architecture.md#decision-records)).
The repository is design-only, so every crate and function named
`kyubi_*` here is planned. SDK facts were read in the source at tag
`matrix-sdk-0.20.0` on 2026-11-28; the references give paths and line
numbers for that tag. Code in the references is adapted from the cited
source and has **not been compiled**.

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
- the account state after `SessionChange::UnknownToken`, which
  [accounts-and-crypto.md, Token refresh and server-side sign-out](../../../docs/accounts-and-crypto.md#token-refresh-and-server-side-sign-out)
  defines (proposed);
- whether a request may leave, and by which route
  ([D16](../../../docs/architecture.md#decision-records)).

`kyubi-matrix` and `kyubi-net` only gather the inputs (membership,
history visibility, `/versions`, resolved settings), convert them into
core types, call the core and carry out the answer. Where the answer
authorizes something, the core returns a capability token (the key-share
permit, the send permit, the `EgressPermit`) that the actor's path takes
by value, so no code path skips the check. Logic Verus cannot reasonably
prove stays outside only under an exception class listed in
[verification.md](../../../docs/verification.md). A helper in
`kyubi-matrix` that decides something because it is quicker to write
there is a defect.

The other rules:

- **Actors are sans-IO
  ([D18](../../../docs/architecture.md#decision-records), decided).** An
  actor's async code keeps every `.await`, task, timeout and SDK call.
  The logic between two awaits is a synchronous step function: the SDK
  value that just arrived, converted, and the actor's state go in; the
  next state and the actions to perform come out. The `UnknownToken`
  step is the model: convert the SDK value into the `soft_logout` flag,
  call `after_unknown_token`, then stop sync and send and publish the
  state. A step that converts SDK types, such as timeline merge and
  local-echo reconciliation, is a candidate verified island (the verus
  skill). A decision written inside an `async fn` is a defect.
- **One `Client` per local account**
  ([D4](../../../docs/architecture.md#decision-records)). Each has its
  own store directory `<data>/accounts/<acct-id>/sdk/`, cache path,
  random store key
  ([D14](../../../docs/architecture.md#decision-records)) and
  `reqwest::Client` from `kyubi_net::make_http_client`. Clients are
  built in one place, `kyubi_matrix::account::build_client`
  ([recipe](../../../docs/accounts-and-crypto.md#building-an-accounts-client)).
- **Nothing crosses accounts** except Megolm room keys copied locally
  under a permit from the verified key-share policy
  ([D12](../../../docs/architecture.md#decision-records)), through an
  encrypted export file in the target's `keyshare/tmp/`
  ([Q15](../../../docs/open-questions.md#waiting-on-upstream)). No
  shared HTTP client, store, media cache, image cache, event-handler
  state or task. Never move keys between own accounts over Matrix: no
  to-device messages, no key requests.
- **Account actors own Clients.** The actor owns the `Client`,
  `SyncService`, `RoomListService`, open `Timeline`s, `SpaceService` and
  `ThreadListService`. The UI sends commands and receives `eyeball-im`
  `VectorDiff` streams and status values through `AccountHandle`
  ([architecture.md](../../../docs/architecture.md#runtimes-and-threads)).
  Timeline items cross as **rows**: the actor converts each
  `TimelineItem` into a kyubi-owned `TimelineRow`, because
  `TimelineItem::new` is `pub(crate)` and view tests need fakes. No
  tokio future is awaited on GPUI's executor.
- **Nothing on the wire names kyubi
  ([D23](../../../docs/architecture.md#decision-records), accepted).**
  The User-Agent is exactly `matrix-rust-sdk`, matrix-sdk 0.20.0's own
  default, set in `kyubi-net` as `SDK_DEFAULT_USER_AGENT` because
  `.http_client(..)` bypasses the SDK's default; a test compares it with
  the pinned SDK source. No device display name by default: password and
  SSO logins do not call `.initial_device_display_name(..)`, and
  dehydrated devices get no name of kyubi's own (`create` gets `None`,
  so the SDK uses its constant "Dehydrated device"). After an OAuth
  login, kyubi clears the name the authorization server derived where
  the server allows it
  ([Q12](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
  A name is sent only when the user asks for one: typed after the spec's
  warning that device names are public, or picked from the verified
  generator. OAuth client metadata is the minimum the server accepts,
  never with `logo_uri`. The rustls configuration and `Accept-Encoding`
  stay as matrix-sdk's default feature set produces them, with no
  post-quantum or cipher changes. No kyubi-specific event type,
  account-data type or unstable identifier is sent by default (gotcha
  33). No MXID, room ID or server name in file, keyring, log or span
  names: use the `acct-id`.
- **No implicit network configuration
  ([D20](../../../docs/architecture.md#decision-records), decided).**
  Every `reqwest::Client` gets exactly one `Proxy::all` (the account's
  SOCKS endpoint, or the URL the user entered) or `.no_proxy()`. Never
  call `ClientBuilder::proxy`, never read a proxy from the environment
  or the OS, and never leave the default, which reads `HTTP_PROXY`
  (gotcha 3). An environment variable may pre-fill onboarding, never
  change a running account
  ([transport-and-tor.md](references/transport-and-tor.md#network-policies)).
- **Every egress path is decided and inventoried
  ([D16](../../../docs/architecture.md#decision-records), decided).**
  `kyubi-core::egress` takes the network policy, the destination class,
  the transport, the settings and the stage (onboarding before the
  account exists, or running) and returns the `EgressPermit` that
  `kyubi-net` requires. A path to the account's own homeserver needs its
  row in the
  [egress inventory](../../../docs/privacy-and-security.md#egress-inventory).
  Anything that contacts another host, or sends new content or metadata,
  passes the
  [third-party egress review](../../../docs/privacy-and-security.md#third-party-egress-review)
  before merge: off by default, through `kyubi-net`, its own isolation
  token per destination over Tor, and a statement of what the third
  party learns. Two login paths are easy to get wrong (routes proposed):
  - The OAuth or SSO page opens in the system browser, outside any
    proxy. For `tor` and `tor-external` accounts kyubi never opens it;
    it offers copy, a QR code and pasting the redirect back
    ([Login without leaving Tor](../../../docs/privacy-and-security.md#login-without-leaving-tor)).
    `ClientMetadata` never sets `logo_uri` (gotcha 32).
  - `.well-known` discovery for a typed server name runs on submit,
    never per keystroke, through the `kyubi-net` client for the chosen
    policy, on a throwaway slot under Tor; after login the actor
    rebuilds the `Client` on the account's own slot
    ([Network policies](../../../docs/privacy-and-security.md#network-policies)).
- **Privacy defaults before the first sync.** After *every* `build()`,
  call `client.set_presence(PresenceState::Offline, None, false)` before
  `SyncService::start`. Receipts are `ReceiptType::ReadPrivate` unless
  `privacy.receipts.public` resolves true; `typing_notice` only when
  `privacy.typing.send` is on. Receipts and typing go only from the
  account `kyubi-core` names for the focused panel, and no action fans
  out to several accounts at once
  ([D11](../../../docs/architecture.md#decision-records)).
- **No URL previews.** Never call `Media::get_media_preview` except at
  the one gated site
  [privacy-and-security.md](../../../docs/privacy-and-security.md#matrix-leak-controls)
  defines (`privacy.url_previews.server`, never in encrypted rooms).
  **Media only through the account's own `Client`**, on authenticated
  endpoints (gotcha 22); bytes reach GPUI as `ImageSource::Image`, never
  as a URL.
- **Sliding sync by discovery**
  ([D13](../../../docs/architecture.md#decision-records)):
  `VersionBuilder::Discover`, and a "server not supported" state when it
  fails. No `/v3/sync` fallback
  ([Q7](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
- **Tests use kyubi's own constructor and harness homeservers only (D26;
  the allowlist's form is proposed).** An actor `#[tokio::test]` builds
  its `Client` with `kyubi_net::make_http_client` and
  `kyubi_matrix::account::build_client`, pointed at
  `MatrixMockServer::uri()`, with the core's harness allowlist naming
  that URL so the `.onion`-only `http://` rule admits it
  ([Q74](../../../docs/open-questions.md#settled-by-a-test-or-prototype));
  never weaken the rule itself. `MockClientBuilder` is only for SDK
  behaviour in isolation and for the T0 E2EE scenarios (gotcha 29).
  Fixtures use synthetic identifiers on reserved domains. In automation
  (a development build that `kyubi-ctl launch --fixture` starts on an
  isolated data root, D25 and D26), credentials live in the fixture
  store inside that root, never the OS keyring, and the core refuses
  every homeserver not on the harness allowlist. Both behaviours exist
  only in development builds, under a data-root override that carries a
  harness file
  ([testing-and-automation.md](../../../docs/testing-and-automation.md#harness-homeservers-and-the-https-rule)).
- **Feature modules** reach Matrix only through `kyubi-matrix` and
  `kyubi-feature-api`, with the composed event filter and tiered
  identifiers of
  [features-and-mscs.md](../../../docs/features-and-mscs.md).

## Gotchas

Each defeats a reasonable assumption. The evidence, with source paths
and line numbers at `matrix-sdk-0.20.0`, is in
[references/gotchas.md](references/gotchas.md); read the entry before
relying on one.

1. `ClientBuilder::http_client` disables the builder's proxy, user-agent
   and TLS settings; set them on the reqwest builder in `kyubi-net`,
   with the SDK's own User-Agent `matrix-rust-sdk` (D23) and TLS 1.2
   minimum.
2. `ClientBuilder::proxy` calls `Proxy::all` despite its docs; kyubi
   never calls it, and only `socks5h://` resolves names at the proxy.
3. reqwest adds the system proxy unless the builder calls `.proxy(..)`
   or `.no_proxy()` (D20).
4. `Client::builder()` without `.http_client(..)` builds its own client
   with UA `matrix-rust-sdk` and the system proxy.
5. `RequestConfig::timeout` applies to a custom client, `read_timeout`
   does not, and media downloads use `Duration::MAX`
   ([Q41](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
6. The builder default is `VersionBuilder::Unstable`; `Discover` against
   a server without MSC4186 fails in `build()` with
   `ClientBuildError::SlidingSyncVersion`, which maps to "server not
   supported".
7. `build()` uses the network (discovery, `/versions`), so an offline
   restore with `Discover` fails
   ([Q71](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
8. Presence resets to `Online` on every `build()`;
   `set_presence(.., false)` only sets the default.
9. Receipts and typing are call-site rules: `mark_as_read` sends the
   type you pass, `typing_notice` sends.
10. `TimelineBuilder::new` tracks no receipts and shows threaded replies
    inline; `RoomExt::timeline_builder` tracks all. Choose both
    explicitly.
11. `default_event_filter` drops unknown message-like types and
    `msgtype`s; compose it as features-and-mscs.md says.
12. `Timeline::send` takes only `AnyMessageLikeEventContent`; custom
    types use `RoomSendQueue::send_raw(content, event_type)`, whose
    argument order is the reverse of `Room::send_raw`.
13. The send queue disables itself after repeated failures; watch
    `subscribe_errors()` and call `set_enabled(true)`.
14. `sqlite_store(path, passphrase)` runs the KDF on every open; use
    `sqlite_store_with_config_and_cache_path` with a key.
15. Store file names are fixed per directory, so two accounts in one
    directory share a store. Never do it.
16. Crypto defaults are lax (`AllDevices`, `Untrusted`); kyubi uses
    `IdentityBasedStrategy` and `CrossSignedOrLegacy` from
    `matrix_sdk_base::crypto`, fixed at build.
17. File-imported keys stay `AuthenticityNotGuaranteed`; never hide the
    shield
    ([Q10](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
18. `m.forwarded_room_key` across users is rejected both ways.
19. MSC4268 history sharing runs inside `invite_user_by_id`, and its
    error aborts the invite
    ([Q70](../../../docs/open-questions.md#for-the-user)).
20. `OlmMachine` is `pub(crate)`; key copies go through
    `export_room_keys` with the permit's `admit` as predicate, and
    `import_room_keys`.
21. Sessions are not persisted for you: write the session payload to the
    keyring on login and on every `TokensRefreshed`. The state after
    `UnknownToken` is the core's `after_unknown_token`
    ([Token refresh](../../../docs/accounts-and-crypto.md#token-refresh-and-server-side-sign-out)).
22. `DefaultMediaFetcher` and `get_media_preview` fall back to
    unauthenticated `/v3` media; kyubi needs its own `MediaFetcher`
    ([Q73](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
23. MAS may name the device from the browser; kyubi clears that name
    right after OAuth login where the server allows it, and whether it
    can is open (D23,
    [Q12](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
24. Room version 12 room IDs carry no server name; never derive a server
    from a room ID.
25. v12 creators' power comes from `m.room.create`; use
    `Room::power_levels()`, never the raw content.
26. Unknown events keep only their type; the actor copies
    `original_json()` into the `TimelineRow`
    ([Q48](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
27. ruma features unify across the graph; give every match on a
    `#[non_exhaustive]` enum a wildcard arm.
28. matrix-sdk breaks every 2–3 months; on a bump, re-read each API this
    skill names and update the skill in the same commit.
29. `MockClientBuilder` tests the SDK, not kyubi; point `build_client`
    at `server.uri()`, except for the T0 E2EE scenarios
    ([Q99](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
30. Imported keys go to the target's backup, and nothing suppresses or
    deletes them
    ([Q9](../../../docs/open-questions.md#settled-by-a-test-or-prototype),
    [Q61](../../../docs/open-questions.md#waiting-on-upstream)).
31. matrix-sdk-ui aggregates only unstable polls and never edits of
    custom types; reactions on `Other` items are untested
    ([Q63](../../../docs/open-questions.md#waiting-on-upstream),
    [Q49](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
32. `ClientMetadata` must never set `logo_uri`: MAS's consent page would
    fetch it in the user's browser, outside Tor (accepted in D23; the
    rest of the
    [OAuth client metadata](../../../docs/privacy-and-security.md#oauth-client-metadata)
    is proposed).
33. Never put "kyubi" in anything that leaves the machine: no header,
    User-Agent, device display name, OAuth client metadata field, event
    type, account-data type, state key or unstable identifier names it
    (D23). Few people run kyubi, so the name singles a user out. Local
    file, directory, keyring and log names, and crate names, may say
    kyubi. An opt-in feature that needs a kyubi identifier, such as
    settings sync ([Q18](../../../docs/open-questions.md#for-the-user)),
    is off by default and tells the user, when turned on, that the
    homeserver will learn the client's name.

## References

Load the one that matches the task. Each is self-contained.

- [references/gotchas.md](references/gotchas.md): the gotchas above,
  with their source evidence.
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
for anything rendered; `verus` for `kyubi-core`, `kyubi-socks` and
verified islands.
