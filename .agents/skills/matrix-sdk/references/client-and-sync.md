# Client, sessions and sync

How an account's owner task builds, restores and runs one
`matrix_sdk::Client`. Source paths are relative to
`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/`,
read on 2026-11-28. Snippets are adapted from that source; they have
**not been compiled**. Gotcha numbers refer to SKILL.md and
[gotchas.md](gotchas.md).

## Contents

- [Building an account's Client](#building-an-accounts-client)
- [What the builder does on the network](#what-the-builder-does-on-the-network)
- [Sessions: login, persist, restore, refresh](#sessions-login-persist-restore-refresh)
- [Privacy defaults after every build](#privacy-defaults-after-every-build)
- [SyncService](#syncservice)
- [RoomListService](#roomlistservice)
- [The send queue](#the-send-queue)
- [Testing against a mock homeserver](#testing-against-a-mock-homeserver)

## Building an account's Client

A recommended recipe. Put it in one function that every account goes
through, so tests exercise what ships.

```rust
// One constructor per project. Not compiled.
use matrix_sdk::{Client, SqliteStoreConfig, ThreadingSupport};
use matrix_sdk::sliding_sync::VersionBuilder;
use matrix_sdk_base::crypto::{CollectStrategy, DecryptionSettings, TrustRequirement};

let http = make_http_client(&account)?;              // the project's one reqwest constructor
let store = SqliteStoreConfig::with_low_memory_config(&dirs.sdk)
    .key(Some(&*store_key));                          // random high-entropy key, no KDF
let client = Client::builder()
    .server_name_or_homeserver_url(&account.homeserver)
    .http_client(http)                                // replaces proxy/UA/TLS settings
    .sqlite_store_with_config_and_cache_path(store, Some(&dirs.cache))
    .sliding_sync_version_builder(VersionBuilder::Discover)
    .handle_refresh_tokens()
    .with_encryption_settings(enc.encryption_settings())
    .with_room_key_recipient_strategy(enc.collect_strategy())   // MSC4153
    .with_decryption_settings(enc.decryption_settings())        // MSC4153
    .with_enable_share_history_on_invite(true)                  // MSC4268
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

For the last row the crate that builds the Client needs
`matrix-sdk-base` as a direct dependency. Keep it at the same version as
`matrix-sdk`.

Builder defaults (`ClientBuilder::new`,
`matrix-sdk/src/client/builder/mod.rs` L156–196) and the recommended
values:

| Setting | SDK default | Recommended | Builder method |
|---|---|---|---|
| Sliding sync version | `Unstable`, no discovery (L159) | `Discover` | `sliding_sync_version_builder` L294 |
| Store | in-memory stores (`matrix-sdk-base/src/store/mod.rs` L828–831) | SQLite, raw key | `sqlite_store_with_config_and_cache_path` L333 |
| HTTP client | SDK-built, UA `matrix-rust-sdk`, system proxy | the project's constructor | `http_client` L497 |
| Refresh tokens | off (L170) | on | `handle_refresh_tokens` L537 |
| Recipient strategy | `CollectStrategy::AllDevices` | `IdentityBasedStrategy` | `with_room_key_recipient_strategy` L560 |
| Sender trust | `TrustRequirement::Untrusted` (L177–179) | `CrossSignedOrLegacy` | `with_decryption_settings` L567 |
| Share history on invite | on (L181) | on, if the product wants MSC4268 | `with_enable_share_history_on_invite` L580 |
| Event cache | on (L184) | on | `with_event_cache` L610 |
| Threading | `Disabled` (L187) | `Enabled` when the client shows threads | `with_threading_support` L635 |
| Media fetcher | `DefaultMediaFetcher` (L195) | your own, authenticated only (gotcha 22; no verified design) | `media_fetcher` L201 |

The recipient strategy, decryption settings and threading support exist
only as builder inputs. Changing one means dropping the `Client` and
building a new one from the same directories.

Stores. `sqlite_store_with_config_and_cache_path(config, Some(cache))`
keeps the state and crypto stores under the config's path and opens the
event-cache and media stores under `cache` with the same config and key.
`SqliteStoreConfig::key` "is assumed to be high entropy so no derivation
is run over it" (`matrix-sdk-sqlite/src/lib.rs` L207–214); `passphrase`
runs the KDF on every open (L174). `with_low_memory_config` (L147) suits
a process with many accounts: the default config gives each of the four
stores a pool of up to `max(2, physical_cpus * 4)` connections. Its
memory and file-handle cost per account is unmeasured.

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
that client's proxy settings.

As of 2026-11-28, MSC4186 (simplified sliding sync) was merged in the
MSC repository on 2026-06-29 but in no spec release up to v1.19, and
Synapse v1.166.0 advertised only the unstable
`org.matrix.simplified_msc3575` flag (`synapse/config/experimental.py`
L124 in [element-hq/synapse](https://github.com/element-hq/synapse)).
Re-check before choosing `Stable` or `DiscoverStable`; `Discover`
accepts either flag. Other server implementations were not checked.

**Login** uses `server_name_or_homeserver_url` and `Discover`, so a
`SlidingSyncVersion` error can become a "server not supported" state
before the user types credentials. Discovery for a typed server name
happens before the account exists. Recommended handling where privacy
matters:

- choose the account's proxy or network setting first, and build that
  setting's HTTP client before `build()` is called;
- run discovery when the user submits the server name, never per
  keystroke, because each partial domain is a different host;
- under Tor, make requests before the account exists on a throwaway
  isolation slot, so a failed attempt is not linked to the account
  created later; once login succeeds, rebuild the `Client` on the
  account's own slot and restore the session just obtained;
- never act automatically on the `m.identity_server`, `m.tile_server` or
  `m.integrations` keys in the `.well-known` answer.

**Restore at startup while offline** fails at step 2 if the recipe above
is used unchanged (gotcha 7). One option, **unverified**: store the
resolved homeserver URL and the selected `Version`, rebuild with
`homeserver_url(saved)` and `VersionBuilder::Stable` or `Unstable`,
then, once online, compare with
`client.available_sliding_sync_versions()` (`sliding_sync/client.rs`
L194) and call `client.set_sliding_sync_version(..)` (`client/mod.rs`
L825) or restart the account's task. Test it before relying on it.

## Sessions: login, persist, restore, refresh

**Password.** `client.matrix_auth().login_username(id, password)`
(`authentication/matrix/mod.rs` L175) returns a `LoginBuilder`; call
`.request_refresh_token()` (L157), then `.await`. Call
`.initial_device_display_name(name)` (`login_builder.rs` L137) only with
a name the user typed or chose after the spec's warning that device
names are public. Without that call the SDK sends no display name at
all; Synapse then stores none, and no later rename can get back to that
state (gotcha 23). SSO logins follow the same rule. Dehydrated devices:
`dehydrated_devices().create` with `None` makes the SDK use its constant
"Dehydrated device".

**OAuth.**
`client.oauth().login(redirect_uri, device_id, registration_data, additional_scopes)`
(`authentication/oauth/mod.rs` L941) returns a URL builder; finish with
`finish_login(UrlOrQuery)` (L976). The authorization server may have
named the device from the browser (MAS does), and no call is known to
clear it: `client.rename_device(device_id, name)` (`client/mod.rs`
L3549) only overwrites the name, and an empty string is stored and
returned to key queries (gotcha 23). Call `rename_device` only with a
name the user asked for.

The browser step is the one part of OAuth login that does not use the
account's HTTP client: the system browser contacts the authorization
server from the user's real address, outside any proxy. Every other
OAuth request goes through the client given to `http_client`
(`authentication/oauth/mod.rs` L287). For accounts behind Tor or a
proxy, do not open the system browser; show the URL to copy or scan and
accept the redirect URL pasted back into `finish_login`. QR login
(`OAuth::login_with_qr_code`, feature `qrcode`) is another route that
stays on the account's client.

`registration_data` is a `ClientRegistrationData` holding a
`Raw<ClientMetadata>` (`oauth/mod.rs` L1891–1894; the `login` doc
example converts the `Raw` with `.into()`, L923). Build the metadata
with `ClientMetadata::new` (`authentication/oauth/registration.rs`
L133), which leaves `logo_uri`, `policy_uri` and `tos_uri` as `None`
(L143–145). Never assign `logo_uri` (gotcha 32). Spec v1.19 makes
`client_name` optional and `client_uri` required, and every other URI
must be on the `client_uri` host or a subdomain
([spec v1.19, client registration](https://spec.matrix.org/v1.19/client-server-api/#client-registration)).
Whether every server accepts a registration without `client_name` is
untested. MAS rejects a missing `client_uri` unless its admin allows it
(checked in MAS `main`, undated in the record; re-read before relying on
it,
[client_registration.rego](https://github.com/element-hq/matrix-authentication-service/blob/main/policies/client_registration/client_registration.rego)).
Without `client_name`, MAS's consent page shows the `client_id` and the
simplified `client_uri` instead. MAS reuses an existing `client_id` when
a public client registers a byte-identical body (checked in MAS `main`,
undated in the record), so identical metadata from every install puts
all of a client's users behind one `client_id` per server, and any
per-install variation (a random redirect path, a localized field) links
one install's accounts.

Login with the OAuth device authorization grant (MSC4341, spec v1.18)
has a public API since 0.21.0:
`OAuth::login_with_device_code(device_id, registration_data, additional_scopes)`
returns a `DeviceCodeLogin` with `verification_uri()` and `user_code()`
to show, and `finish()` to wait for the login
(`authentication/oauth/mod.rs` L1357). Registration data passed to it
gains the `DeviceCode` grant type. In 0.20
`request_device_authorization` is private and used only by QR login.

**Persist.** The SDK persists the crypto and state stores, not the
tokens. The OAuth module docs say to "listen to session tokens changes
after logging in with `Client::subscribe_to_session_changes()` to
persist them on every change" (`authentication/oauth/mod.rs` L103–113).
`Client::session()` returns
`AuthSession { Matrix(MatrixSession) | OAuth(Box<OAuthSession>) }`,
which does not derive serde (`authentication/mod.rs` L190–199); its two
payloads do (`matrix/mod.rs` L857, `oauth/mod.rs` L1788). Store the
payload with a kind tag in a secret store (an OS keyring, for example),
keyed by a local account identifier rather than the MXID.

```rust
// In the account's owner task. Not compiled.
let mut changes = client.subscribe_to_session_changes();   // client/mod.rs L4055
while let Ok(change) = changes.recv().await {
    match change {
        SessionChange::TokensRefreshed => secrets.store_session(&account.id, client.session())?,
        SessionChange::UnknownToken(info) => {
            // A step function: convert, decide, carry out the answer.
            // `after_unknown_token` chooses soft-logged-out or signed-out from
            // `info.soft_logout` and the current state; keep it out of async code.
            let next = after_unknown_token(state, info.soft_logout);
            stop_sync_and_send(); publish(next);
        }
    }
}
```

**Restore.** Build exactly as at login (but see the offline caveat
above), then `client.restore_session(session)` (`client/mod.rs` L1848).
It panics if a session was already restored or logged in, so call it
once per `Client`.

## Privacy defaults after every build

```rust
// After build() and restore_session(), before SyncService::start(). Not compiled.
client.set_presence(PresenceState::Offline, None, false).await?; // unless the user publishes presence
```

`set_presence` writes the in-memory default used by every generated sync
request and sends nothing when `immediate` is false (`client/mod.rs`
L938–962). The default is `Online` again in every new `Client` (builder
L786). Sliding sync reads it per request (`sliding_sync/mod.rs` L570).
Presence is published to everyone in shared rooms, so offline by default
is the private choice.

Receipts and typing have no client-wide switch. Pass
`ReceiptType::ReadPrivate` (spec v1.4: servers must not send
`m.read.private` to others) to `Timeline::mark_as_read` unless the user
chose public receipts for that room, and never call
`Room::typing_notice` unless typing notices are on. In a multi-account
client, decide which single account sends for the focused view, and
never send from several accounts at once.

## SyncService

`matrix_sdk_ui::sync_service::SyncService` runs one room-list sliding
sync and one encryption sync per account
(`matrix-sdk-ui/src/sync_service.rs`).

```rust
// Not compiled.
let sync = SyncService::builder(client.clone())        // L620
    .with_parent_span(account_span.clone())             // L872; no MXID in span names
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
resume within about a second of each other, which links them for an
observer. A multi-account client that cares about linkage restarts each
account after its own random delay instead; never start several
accounts' sync services in one loop without such delays.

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
// forward `diffs` (Vec<VectorDiff<RoomListItem>>) to the UI, tagged with the account
controller.add_one_page();                                       // L440, when the UI nears the end
```

- The stream yields nothing until `set_filter` is called, then a
  `VectorDiff::Reset` per filter change (room_list.rs L135–139).
- Filters (`room_list_service::filters`, `filters/mod.rs` L87–103):
  `new_filter_all`, `_any`, `_not`, `_category`, `_favourite`,
  `_low_priority`, `_invite`, `_joined`, `_non_left`, `_none`,
  `_read_receipts`, `_space`, `_identifiers`, `_fuzzy_match_room_name`,
  `_normalized_match_room_name`, `_deduplicate_versions`. Sorters are in
  `room_list_service/sorters/`.
- `RoomList::loading_state()` (L120) gives `NotLoaded` or `Loaded`.
- `room_list.room(room_id)` (L482) returns the `matrix_sdk::Room`.
- `set_room_subscriptions(&[..])` (L497) for rooms with an open view, so
  their events arrive whatever the list window is.
- Space filtering: `new_filter_identifiers` over that account's
  `SpaceFilter.descendants` (see
  [timeline-threads-spaces.md](timeline-threads-spaces.md#spaces)).

With several accounts, keep each account's stream separate and tagged.
Merging lists (order, folding a room two accounts share) is a decision
over plain keys (account, room ID, recency, unread counts) that belongs
outside the SDK glue.

## The send queue

Every `Client` has a send queue, enabled at build (builder L745). If the
project has a send-as check, the send path takes its permit by value so
nothing reaches the queue without it.

- `room.send_queue()` (`send_queue/mod.rs` L514) gives a
  `RoomSendQueue`: `send(AnyMessageLikeEventContent)` (L665),
  `send_raw(Raw<..>, event_type)` (L594), `subscribe()` (L737) for local
  echoes.
- After repeated failures the whole Client's queue disables itself (doc
  at L589–593). `client.send_queue().subscribe_errors()` (L406) reports
  it, and `set_enabled(true)` (L346) re-enables it, for example when
  sync is `Running` again.
- `Timeline::send`, `send_reply`, `edit` and `redact` go through the
  queue; `Timeline::send_attachment` does not unless `.use_send_queue()`
  (experimental) is called. `Room::send` and `Room::send_raw` do not,
  and produce no local echo.

## Testing against a mock homeserver

Drive the project's real Client constructor, pointed at matrix-sdk's
`MatrixMockServer`, so the test covers what ships: the HTTP client, the
store recipe, the builder settings above and the session restore.

matrix-sdk's `testing` feature (in `[dev-dependencies]` only) provides
`test_utils::mocks::MatrixMockServer`
(`matrix-sdk/src/test_utils/mocks/mod.rs`): `new()` L198, `uri()` L234,
`mock_versions()` L1192 (with `.with_simplified_sliding_sync()` L4129,
`.with_versions(..)` L4150, `.with_feature(..)` L4113),
`mock_well_known()` L1238, `mock_login()` L1585, `mock_sliding_sync()`
L402, `mock_room_send()` L503, `mock_media_download()` L1676.

```rust
// Not compiled.
#[tokio::test]
async fn restored_account_reaches_syncing() {
    let server = MatrixMockServer::new().await;
    server.mock_versions().with_simplified_sliding_sync().ok().mount().await;
    // An account whose homeserver is server.uri() (http://127.0.0.1:port),
    // no proxy, a temporary data directory and a random store key.
    let client = build_client(/* that account */).await?;   // the project's constructor
    client.restore_session(mock_matrix_session()).await?;   // test_utils/client.rs L266
    // drive the owner task; assert on the requests the server saw
}
```

- With `server_name_or_homeserver_url`, the `.well-known` request gets a
  404 from the mock server and discovery falls through to `/versions` at
  the same URL (`client/builder/homeserver_config.rs` L163–185), so
  mounting `mock_versions()` is enough. Mount `mock_well_known()` only
  to test delegation. A full sync test also mounts `mock_who_am_i()` and
  the sliding-sync mock.
- `mock_matrix_session()` carries the access token the mock endpoints
  expect by default (`expect_default_access_token`).
- `MatrixMockServer` serves plain HTTP on loopback. If the project
  refuses `http://` homeservers (for example, accepting it only for
  `.onion` hosts), admit the mock server through a test-only allowlist
  naming that exact scheme, host and port, empty in release builds.
  Never weaken the production check to make a test pass.
- `MockClientBuilder` (`server.client_builder()`, L224) is for tests of
  SDK behaviour in isolation, such as checking what an SDK call sends
  before relying on it. It builds with
  `Client::builder().homeserver_url(..)`, retries off, preset server
  versions, in-memory stores, no `.http_client(..)`, and a restored mock
  session (`test_utils/client.rs` L41–56, L130–141). Passing the
  project's settings through `on_builder` (L124) still skips its
  constructor, so it does not stand in for a real test.
- **The encryption-mock exception.** The encryption mocks map a bearer
  token to a user only for clients built with
  `client_builder_for_crypto_end_to_end`, which registers a `TOKEN_<n>`
  mapping and returns a `MockClientBuilder`; any other token hits
  `.expect("Expect this token to be known, …")`
  (`src/test_utils/mocks/encryption.rs`, read 2026-11-29). So
  end-to-end-encryption mock scenarios use `MockClientBuilder` clients;
  run the same scenarios through the real constructor against a local
  homeserver as well. Whether restoring the registered token into the
  project's client closes the gap is untested.
- **Fixtures.** Identifiers are synthetic, on reserved domains, never
  taken from a real account. If the project has a test or automation
  mode that stores credentials, keep them in a fixture store inside an
  isolated data root rather than the OS keyring, and refuse homeservers
  not on the test allowlist; neither behaviour belongs in a release
  build.

Tests worth keeping, all `#[tokio::test]`, through the real constructor:

- A server without either MSC4186 flag yields the "server not supported"
  state, from a `ClientBuildError::SlidingSyncVersion`.
- After build and restore, the first sliding-sync request carries
  `set_presence: offline`.
- Two accounts in one process: adding the second leaves the first's
  cross-signing status and backup version unchanged.
- `TokensRefreshed` rewrites the stored session; `UnknownToken` passes
  `soft_logout` and the current state to the decision function and
  publishes the state it returns, stopping sync and send.
