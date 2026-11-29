# Client, sessions and sync

How an account actor in `kyubi-matrix` builds, restores and runs one
account's `matrix_sdk::Client`. Source paths are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`,
read on 2026-11-28. Snippets are adapted from that source and from
[accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md); they
have **not been compiled**.

Decision IDs (D4, D12, ...) refer to
[architecture.md](../../../../docs/architecture.md#decision-records) and
Q-numbers to
[open-questions.md](../../../../docs/open-questions.md).

## Contents

- [Building an account's Client](#building-an-accounts-client)
- [What the builder does on the network](#what-the-builder-does-on-the-network)
- [Sessions: login, persist, restore, refresh](#sessions-login-persist-restore-refresh)
- [Privacy defaults after every build](#privacy-defaults-after-every-build)
- [SyncService](#syncservice)
- [RoomListService](#roomlistservice)
- [The send queue](#the-send-queue)
- [Testing an actor against a mock homeserver](#testing-an-actor-against-a-mock-homeserver)

## Building an account's Client

**Status: proposed.** The authority is
[accounts-and-crypto.md, Building an account's Client](../../../../docs/accounts-and-crypto.md#building-an-accounts-client).
The recipe is repeated here so the imports and defaults sit beside it.
If the two differ, that document wins and this file is fixed in the same
commit.

```rust
// kyubi-matrix::account::build_client (planned). Not compiled.
use matrix_sdk::{Client, SqliteStoreConfig, ThreadingSupport};
use matrix_sdk::sliding_sync::VersionBuilder;
use matrix_sdk_base::crypto::{CollectStrategy, DecryptionSettings, TrustRequirement};

let http = kyubi_net::make_http_client(&acct, &acct.network)?; // UA "matrix-rust-sdk" (D23), proxy per policy
let store = SqliteStoreConfig::with_low_memory_config(&dirs.sdk)
    .key(Some(&*store_key));                                    // D14
let client = Client::builder()
    .server_name_or_homeserver_url(&acct.homeserver)
    .http_client(http)                                          // replaces proxy/UA/TLS settings
    .sqlite_store_with_config_and_cache_path(store, Some(&dirs.cache))
    .sliding_sync_version_builder(VersionBuilder::Discover)     // D13
    .handle_refresh_tokens()
    .with_encryption_settings(enc.encryption_settings())
    .with_room_key_recipient_strategy(enc.collect_strategy())   // MSC4153
    .with_decryption_settings(enc.decryption_settings())        // MSC4153
    .with_enable_share_history_on_invite(true)                  // MSC4268, D12
    .with_threading_support(ThreadingSupport::Enabled { with_subscriptions })
    .build()
    .await?;
```

Import paths, checked in source:

| Item | Path | Where |
|---|---|---|
| `SqliteStoreConfig` | `matrix_sdk::SqliteStoreConfig` (re-export of matrix-sdk-sqlite) | `matrix-sdk/src/lib.rs` L91–94 |
| `ThreadingSupport` | `matrix_sdk::ThreadingSupport` (from matrix-sdk-base) | `matrix-sdk-base/src/client.rs` L193 |
| `VersionBuilder` | `matrix_sdk::sliding_sync::VersionBuilder` | `matrix-sdk/src/sliding_sync/mod.rs` L33 |
| `EncryptionSettings`, `BackupDownloadStrategy` | `matrix_sdk::encryption::` | `matrix-sdk/src/encryption/mod.rs` L265, L286 |
| `CollectStrategy`, `DecryptionSettings`, `TrustRequirement` | `matrix_sdk_base::crypto::` only; matrix-sdk does not re-export them | `matrix-sdk/src/client/builder/mod.rs` L38 imports them this way |

For these types the
[crate map](../../../../docs/architecture.md#crate-map) lists
`matrix-sdk-base` as a direct dependency of `kyubi-matrix`. Keep it at
the same version as `matrix-sdk`.

Builder defaults (`ClientBuilder::new`,
`matrix-sdk/src/client/builder/mod.rs` L156–196) and what kyubi sets:

| Setting | SDK default | kyubi | Builder method |
|---|---|---|---|
| Sliding sync version | `Unstable`, no discovery (L159) | `Discover` (D13) | `sliding_sync_version_builder` L294 |
| Store | in-memory stores (`matrix-sdk-base/src/store/mod.rs` L828–831) | SQLite, raw key | `sqlite_store_with_config_and_cache_path` L333 |
| HTTP client | SDK-built, UA `matrix-rust-sdk`, system proxy | `kyubi-net`'s | `http_client` L497 |
| Refresh tokens | off (L170) | on | `handle_refresh_tokens` L537 |
| Recipient strategy | `CollectStrategy::AllDevices` | `IdentityBasedStrategy` | `with_room_key_recipient_strategy` L560 |
| Sender trust | `TrustRequirement::Untrusted` (L177–179) | `CrossSignedOrLegacy` | `with_decryption_settings` L567 |
| Share history on invite | on (L181) | on (D12) | `with_enable_share_history_on_invite` L580 |
| Event cache | on (L184) | on | `with_event_cache` L610 |
| Threading | `Disabled` (L187) | `Enabled` when `features.threads` is on | `with_threading_support` L635 |
| Media fetcher | `DefaultMediaFetcher` (L195) | proposed: kyubi's, authenticated only (SKILL.md gotcha 22; design open, [Q73](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)) | `media_fetcher` L201 |

The recipient strategy, decryption settings and threading support exist
only as builder inputs. Changing one means the actor drops the `Client`
and builds a new one from the same directories.

Stores. `sqlite_store_with_config_and_cache_path(config, Some(cache))`
keeps the state and crypto stores under the config's path and opens the
event-cache and media stores under `cache` with the same config and key
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#what-each-account-owns)).
`SqliteStoreConfig::key` "is assumed to be high entropy so no derivation
is run over it" (`matrix-sdk-sqlite/src/lib.rs` L207–214); `passphrase`
runs the KDF on every open (L174). `with_low_memory_config` (L147) is
kyubi's default for many accounts
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#store-configuration-with-many-accounts));
its cost per account is unmeasured
([Q33](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

## What the builder does on the network

`ClientBuilder::build()` (L676) is not offline:

1. `HomeserverConfig::discover` (L721). With
   `server_name_or_homeserver_url` this may fetch `.well-known` and
   `/versions`. With `homeserver_url` it parses the URL and requests
   nothing (`matrix-sdk/src/client/builder/homeserver_config.rs`
   L69–78).
2. If the version builder is `Discover*` and step 1 returned no
   `/versions`, it fetches `/versions` (L723–728). Then
   `VersionBuilder::build` fails with `NoVersionIsSet` when neither
   `org.matrix.simplified_msc3575.stable` nor
   `org.matrix.simplified_msc3575` is advertised
   (`sliding_sync/client.rs` L169–179), surfaced as
   `ClientBuildError::SlidingSyncVersion` (builder L1004).

Both requests go through the HTTP client given to `http_client`
(`discover_homeserver`, `homeserver_config.rs` L194–213), so they obey
that client's network policy.

**Login** uses `server_name_or_homeserver_url` and `Discover`. A
`SlidingSyncVersion` error becomes the account's `Unsupported` state
before the user types credentials
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#adding-an-account)).
Discovery for a typed server name happens before the account exists, and
it is a path in the
[egress inventory](../../../../docs/privacy-and-security.md#egress-inventory)
(D16). Its route is **proposed** in
[privacy-and-security.md, Onboarding](../../../../docs/privacy-and-security.md#network-policies):

- the user chooses the network policy first, and `kyubi-net` builds that
  policy's client before `build()` is called;
- discovery runs when the user submits the server name, never per
  keystroke, because each partial domain is a different host;
- under `tor` and `tor-external`, requests made before the account
  exists use a throwaway slot, so a failed attempt is not linked to the
  account created later;
- once login succeeds, the actor rebuilds the `Client` with a
  `kyubi-net` client on the account's own slot, restores the session it
  just obtained, and the throwaway slot is removed;
- the `m.identity_server`, `m.tile_server` and `m.integrations` keys in
  the answer are never acted on automatically.

**Restore at startup while offline** fails at step 2 if the recipe above
is used unchanged. How kyubi restores offline is open
([Q71](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
One option, **proposed and not decided**: store the resolved homeserver
URL and the selected `Version` in the account registry, rebuild with
`homeserver_url(saved)` and `VersionBuilder::Stable` or `Unstable`,
then, once online, compare with
`client.available_sliding_sync_versions()` (`sliding_sync/client.rs`
L194) and call `client.set_sliding_sync_version(..)` (`client/mod.rs`
L825) or restart the actor. Do not implement it until Q71 is answered.

## Sessions: login, persist, restore, refresh

**Password.** `client.matrix_auth().login_username(id, password)`
(`authentication/matrix/mod.rs` L175) returns a `LoginBuilder`; call
`.request_refresh_token()` (L157), then `.await`. Do not call
`.initial_device_display_name(name)` (`login_builder.rs` L137) unless
the user asked for a name, typed after the spec's warning that device
names are public or picked from the verified generator. Without that
call the SDK sends no display name at all, which is what D23 requires:
Synapse then stores none, and no later rename can get back to that state
([privacy-and-security.md](../../../../docs/privacy-and-security.md#user-agent-and-device-display-names)).
SSO logins follow the same rule.

**OAuth.**
`client.oauth().login(redirect_uri, device_id, registration_data, additional_scopes)`
(`authentication/oauth/mod.rs` L941) returns a URL builder; finish with
`finish_login(UrlOrQuery)` (L976). The authorization server may have
named the device from the browser (MAS does). D23 has kyubi clear that
name at once where the server allows it; whether any call can is
[Q12](../../../../docs/open-questions.md#settled-by-a-test-or-prototype),
so do not write one until Q12 is answered.
`client.rename_device(device_id, name)` (`client/mod.rs` L3549) only
overwrites the name, and an empty string is stored and returned to key
queries, so it is not a way to clear it (gotcha 23). Call
`rename_device` only with a name the user asked for. The browser step is
the one part of OAuth login that does not use the account's HTTP client:
the system browser contacts the authorization server from the user's
real address, outside any proxy. It is a path in the
[egress inventory](../../../../docs/privacy-and-security.md#egress-inventory)
(D16). For `tor` and `tor-external` accounts kyubi never opens the
browser itself; it shows the URL to copy or scan and accepts the
redirect URL pasted back into `finish_login` (**proposed**,
[privacy-and-security.md](../../../../docs/privacy-and-security.md#login-without-leaving-tor)).

`registration_data` is a `ClientRegistrationData` holding a
`Raw<ClientMetadata>` (`oauth/mod.rs` L1891–1894; the `login` doc
example converts the `Raw` with `.into()`, L923). Build the metadata
with `ClientMetadata::new` (`authentication/oauth/registration.rs`
L133), which leaves `logo_uri`, `policy_uri` and `tos_uri` as `None`
(L143–145). D23 (accepted) has kyubi send the minimum the server
accepts: set no optional field, `client_name` included, unless a server
requires it, and never assign `logo_uri`. `policy_uri` or `tos_uri` is
set only if a server requires one. MAS's consent page renders the logo
as an `<img>` in the user's browser, so kyubi's project host would see
every user's real address at login
([research/privacy-fingerprinting.md](../../../../docs/research/privacy-fingerprinting.md#ip-leak-oauth-logo_uri-is-fetched-by-the-system-browser-outside-tor)).
Spec v1.19 makes `client_name` optional and `client_uri` required, so
the proposed body has no `client_name`; whether every server accepts
that is untested. The required `client_uri` still names kyubi's project
host to the authorization server; that residual fingerprint has its row
in the
[egress inventory](../../../../docs/privacy-and-security.md#egress-inventory).
The exact field set and keeping it byte-identical across installs are
**proposed**, in
[privacy-and-security.md, OAuth client metadata](../../../../docs/privacy-and-security.md#oauth-client-metadata),
and that document decides if the two differ.

Login with the OAuth device authorization grant (MSC4341) has no public
API in 0.20: `request_device_authorization` is private and used only by
QR login
([Q64](../../../../docs/open-questions.md#waiting-on-upstream)).

**Persist.** The SDK persists the crypto and state stores, not the
tokens. The OAuth module docs say to "listen to session tokens changes
after logging in with `Client::subscribe_to_session_changes()` to
persist them on every change" (`authentication/oauth/mod.rs` L103–113).
`Client::session()` returns
`AuthSession { Matrix(MatrixSession) | OAuth(Box<OAuthSession>) }`,
which does not derive serde (`authentication/mod.rs` L190–199); its two
payloads do (`matrix/mod.rs` L857, `oauth/mod.rs` L1788). The keyring
entry holds the payload with a kind tag, under the `acct-id` (D14).

```rust
// In the account actor. Not compiled.
let mut changes = client.subscribe_to_session_changes();   // client/mod.rs L4055
while let Ok(change) = changes.recv().await {
    match change {
        SessionChange::TokensRefreshed => keyring.store_session(&acct.id, client.session())?,
        SessionChange::UnknownToken(info) => {
            // A sans-IO step (D18): convert, ask the core, carry out the answer.
            // kyubi-core::account_state::after_unknown_token (proposed) chooses
            // SoftLoggedOut or SignedOut; the actor never does.
            let next = after_unknown_token(state, info.soft_logout);
            stop_sync_and_send(); publish(next);
        }
    }
}
```

**Restore.** Build exactly as at login (but see the offline caveat
above, Q71), then `client.restore_session(session)` (`client/mod.rs`
L1848). It panics if a session was already restored or logged in, so the
actor calls it once per `Client`.

## Privacy defaults after every build

**Status: proposed.** Offline presence, private receipts and typing off
are kyubi defaults set in
[privacy-and-security.md](../../../../docs/privacy-and-security.md#matrix-leak-controls);
the focused-account rule is D11, itself proposed. The call order below
is proposed.

```rust
// After build() and restore_session(), before SyncService::start(). Not compiled.
client.set_presence(PresenceState::Offline, None, false).await?; // unless privacy.presence.publish
```

`set_presence` writes the in-memory default used by every generated sync
request and sends nothing when `immediate` is false (`client/mod.rs`
L938–962). The default is `Online` again in every new `Client` (builder
L786). Sliding sync reads it per request (`sliding_sync/mod.rs` L570).

Receipts and typing have no client-wide switch. The actor passes
`ReceiptType::ReadPrivate` to `Timeline::mark_as_read` unless
`privacy.receipts.public` resolves true for (account, room), and never
calls `Room::typing_notice` unless `privacy.typing.send` is on. Which
account may send is a `kyubi-core` decision over the focus and the
panel's context (D11, D15). The core returns one `acct-id` or none, and
an actor sends only with that answer
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#no-side-effects-across-accounts)).

## SyncService

`matrix_sdk_ui::sync_service::SyncService` runs one room-list sliding
sync and one encryption sync per account
(`matrix-sdk-ui/src/sync_service.rs`).

```rust
// Not compiled.
let sync = SyncService::builder(client.clone())        // L620
    .with_parent_span(acct_span.clone())                // L872; span carries acct-id only
    .build()                                            // L882
    .await?;
let room_list = sync.room_list_service();               // L626, Arc<RoomListService>
let mut states = sync.state();                          // L631, Subscriber<State>
sync.start().await;                                     // L644
```

`State` (L65): `Idle`, `Running`, `Terminated`, `Error(Arc<Error>)`,
`Offline`. `SyncService::build` fails with `Error::RoomList(..)` when
the client's sliding sync version is `None` (`room_list_service/mod.rs`
L167 via `sliding_sync/builder.rs` L279).

**Offline mode.** `.with_offline_mode()` (L845) makes the service enter
`State::Offline` when syncing fails and poll `/versions` until it
answers, with a 1 s sleep after a failed probe on top of the request's
own backoff (L54, L211). Calling `start()` in that state retries at
once; `stop()` returns to `Idle`. Every account with offline mode on
probes on the same schedule, so when the network comes back all of them
resume within about a second of each other, which D11 treats as a
linkage signal. Whether kyubi uses offline mode or restarts each actor
after its own random delay is open
([Q72](../../../../docs/open-questions.md#settled-by-a-test-or-prototype)).

Each account's start is preceded by its random per-account delay (D11).
`kyubi-core` computes the order and every delay from a seed the shell
supplies; the actor only waits
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#restoring-at-startup)).
Never start several accounts' sync services in one loop without those
delays.

## RoomListService

`RoomListService::new_with` (`room_list_service/mod.rs` L160) enables
the account-data, receipts, typing and profiles extensions, and the
thread-subscriptions extension when
`client.enabled_thread_subscriptions()` is true (L191–214). These
extensions *receive* receipts and typing; they send nothing.

```rust
// Not compiled.
let all = room_list.all_rooms().await?;                         // L477, RoomList
let (diffs, controller) = all.entries_with_dynamic_adapters(50); // room_list.rs L140
controller.set_filter(Box::new(new_filter_non_left()));          // L426; stream yields Reset
// forward `diffs` (Vec<VectorDiff<RoomListItem>>) to the UI, tagged with acct-id
controller.add_one_page();                                       // L440, when the UI nears the end
```

- The stream yields nothing until `set_filter` is called, then a
  `VectorDiff::Reset` per filter change (room_list.rs L135–139).
- Filters (`room_list_service::filters`, `filters/mod.rs` L87–103):
  `new_filter_all`, `_any`, `_not`, `_category`, `_favourite`,
  `_low_priority`, `_invite`, `_joined`, `_non_left`, `_none`,
  `_read_receipts`, `_space`, `_identifiers`, `_fuzzy_match_room_name`,
  `_normalized_match_room_name`, `_deduplicate_versions`.
- `RoomList::loading_state()` (L120) gives `NotLoaded` or `Loaded`.
- `room_list.room(room_id)` (L482) returns the `matrix_sdk::Room`.
- `set_room_subscriptions(&[..])` (L497) for rooms with an open panel,
  so their events arrive whatever the list window is.

Each account's stream stays separate in `kyubi-matrix`, tagged with its
`acct-id`. The merged list's order, the account filter and the folding
of shared rooms are `kyubi-core` decisions over plain keys (`acct-id`,
room ID, recency, unread counts), and `kyubi-ui` renders the order the
core returns
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#the-merged-room-list)).
The default for a room two accounts share is
[Q16](../../../../docs/open-questions.md#for-the-user).
Space filtering uses `new_filter_identifiers` over that account's
`SpaceFilter.descendants`
([features-and-mscs.md](../../../../docs/features-and-mscs.md#spaces)).

## The send queue

Every `Client` has a send queue, enabled at build (builder L745). The
actor's send path takes the send permit from `kyubi-core`'s send-as
check by value, so nothing reaches the queue without that check
([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)).

- `room.send_queue()` (`send_queue/mod.rs` L514) gives a
  `RoomSendQueue`: `send(AnyMessageLikeEventContent)` (L665),
  `send_raw(Raw<..>, event_type)` (L594), `subscribe()` (L737) for local
  echoes.
- After repeated failures the whole Client's queue disables itself (doc
  at L589–593). `client.send_queue().subscribe_errors()` (L406) reports
  it, and `set_enabled(true)` (L346) re-enables it. The actor does so
  when sync is `Running` again.
- `Timeline::send`, `send_reply`, `edit` and `redact` go through the
  queue; `Timeline::send_attachment` does not unless `.use_send_queue()`
  is called
  ([timeline-threads-spaces.md](timeline-threads-spaces.md#sending-from-a-timeline)).
  `Room::send` and `Room::send_raw` do not, and produce no local echo.

## Testing an actor against a mock homeserver

**Status: proposed.** An actor test drives kyubi's real constructor,
`kyubi_matrix::account::build_client`, pointed at matrix-sdk's
`MatrixMockServer`. That way the test covers what ships: the `kyubi-net`
HTTP client, the store recipe, the builder settings above and the
session restore.

matrix-sdk's `testing` feature (in `[dev-dependencies]` only) provides
`test_utils::mocks::MatrixMockServer`
(`matrix-sdk/src/test_utils/mocks/mod.rs`): `new()` L198, `uri()` L234,
`mock_versions()` L1192 (with `.with_simplified_sliding_sync()` L4129,
`.with_versions(..)` L4150, `.with_feature(..)` L4113),
`mock_well_known()` L1238, `mock_login()` L1585, `mock_sliding_sync()`
L402, `mock_room_send()` L503, `mock_media_download()` L1676.

```rust
// kyubi-matrix test (planned). Not compiled.
#[tokio::test]
async fn restored_account_reaches_syncing() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().with_simplified_sliding_sync().ok().mount().await;
    // An account record whose homeserver is server.uri() (http://127.0.0.1:port),
    // network policy direct, a temporary data directory and a random store key.
    let client = kyubi_matrix::account::build_client(/* that account */).await?;
    client.restore_session(mock_matrix_session()).await?; // test_utils/client.rs L266
    // drive the actor; assert on the requests the server saw
}
```

- With `server_name_or_homeserver_url`, the `.well-known` request gets a
  404 from the mock server and discovery falls through to `/versions` at
  the same URL (`client/builder/homeserver_config.rs` L163–185), so
  mounting `mock_versions()` is enough. Mount `mock_well_known()` only
  to test delegation.
- `mock_matrix_session()` carries the access token the mock endpoints
  expect by default (`expect_default_access_token`).
- `MatrixMockServer` serves plain HTTP on loopback, and
  [privacy-and-security.md](../../../../docs/privacy-and-security.md#onion-homeservers)
  accepts `http://` only for `.onion` hosts, through a `kyubi-core`
  check. The recommended design (proposed, pending
  [Q74](../../../../docs/open-questions.md#settled-by-a-test-or-prototype);
  D26, which keeps it dev-only) gives the core's account-start decision
  a harness allowlist of scheme, host and port. Empty, as in every
  release build, it changes nothing. Non-empty, it admits `http://` for
  exactly the listed homeservers and refuses every other homeserver. The
  test passes the list naming `server.uri()` directly
  ([testing-and-automation.md](../../../../docs/testing-and-automation.md#harness-homeservers-and-the-https-rule)).
  Do not weaken the check itself to make a test pass.
- `MockClientBuilder` (`server.client_builder()`, L224) is for tests of
  SDK behaviour in isolation, such as checking what an SDK call sends
  before kyubi relies on it. It builds with
  `Client::builder().homeserver_url(..)`, retries off, preset server
  versions, in-memory stores, no `.http_client(..)`, and a restored mock
  session (`test_utils/client.rs` L41–56, L130–141). Passing kyubi's
  settings through `on_builder` (L124) still skips `build_client`, so it
  does not stand in for an actor test.
- **The E2EE exception.** The encryption mocks map a bearer token to a
  user only for clients built with
  `client_builder_for_crypto_end_to_end`, which returns a
  `MockClientBuilder`; any other token hits an `expect`
  (`src/test_utils/mocks/encryption.rs`, read 2026-11-29, per
  testing-and-automation.md). So the T0 E2EE scenarios use
  `MockClientBuilder` clients, and the same scenarios run through
  `build_client` in T1a against a local homeserver. Whether restoring
  the registered token into kyubi's client closes the gap is
  [Q99](../../../../docs/open-questions.md#settled-by-a-test-or-prototype).
- **Fixtures.** Identifiers are synthetic, on reserved domains, never
  taken from a real account (AGENTS.md). In automation sessions (D25 and
  D26: a development build that `kyubi-ctl launch --fixture` starts on
  an isolated data root) credentials live in a fixture store inside that
  root, never the OS keyring, and the core's account-start decision
  refuses any homeserver that is not the harness's. Neither applies in a
  release build, even under `--data-root`.

Tests to keep, all `#[tokio::test]` in `kyubi-matrix`, through
`build_client`:

- A server without either MSC4186 flag yields the `Unsupported` state,
  from a `ClientBuildError::SlidingSyncVersion`.
- After build and restore, the first sliding-sync request carries
  `set_presence: offline`.
- Two accounts in one process: adding the second leaves the first's
  cross-signing status and backup version unchanged
  ([accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#cross-signing-bootstrap)).
- `TokensRefreshed` rewrites the keyring entry; `UnknownToken` passes
  `soft_logout` and the current state to `after_unknown_token` and
  publishes the state it returns, stopping sync and send.
