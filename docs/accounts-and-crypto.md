# Accounts and encryption

This document designs requirement **R4**: several Matrix accounts live
and usable at once in one window, not behind a switcher, sharing session
keys. It covers the account model and lifecycle, how several accounts
appear in one window, end-to-end encryption for each account, and the
sharing of room keys between the user's own accounts.

Status: **design only**. Every crate, type, setting and file named here
is planned. Status labels on each part mean:

- **decided**: backed by an accepted decision record in
  [architecture.md](architecture.md#decision-records);
- **proposed**: the recommendation, or backed by a proposed record
  ([D11][dr], [D12][dr] and [D13][dr] are all proposed);
- **open**: waiting on a question in
  [open-questions.md](open-questions.md).

Crate names, glossary terms (local account, account actor, context,
panel, focus, key share, safety order, untrusted layer, verified) and
decision IDs are used exactly as [architecture.md](architecture.md)
defines them. Setting keys follow [configuration.md](configuration.md)'s
convention: snake_case key segments and kebab-case enum values. Under
[D15][dr], every decision named here (the key-share policy, the send-as
check, which account may send a receipt, room-list order, notification
choices, start delays, the account-state transition on `UnknownToken`)
is a `kyubi-core` function over plain data. `kyubi-matrix` and
`kyubi-ui` gather the inputs, call it and carry out its answer. SDK
facts refer to matrix-sdk and matrix-sdk-ui **0.20.0** and spec
**v1.19**. Each one is cited to the research record
[research/matrix-sdk.md](research/matrix-sdk.md) or to upstream source
at tag `matrix-sdk-0.20.0`. Claims marked *[source]* were read in that
source for this document. Claims marked *[inferred]* were not.

## Contents

- [Account model](#account-model)
  - [The account registry and acct-ids](#the-account-registry-and-acct-ids)
  - [What each account owns](#what-each-account-owns)
  - [Building an account's Client](#building-an-accounts-client)
  - [Store configuration with many accounts](#store-configuration-with-many-accounts)
- [Account lifecycle](#account-lifecycle)
  - [States](#states)
  - [Adding an account](#adding-an-account)
  - [Restoring at startup](#restoring-at-startup)
  - [Token refresh and server-side sign-out](#token-refresh-and-server-side-sign-out)
  - [Removing an account](#removing-an-account)
  - [Signing out everywhere](#signing-out-everywhere)
- [Several accounts in one window](#several-accounts-in-one-window)
  - [Account markers](#account-markers)
  - [The merged room list](#the-merged-room-list)
  - [A room joined by two local accounts](#a-room-joined-by-two-local-accounts)
  - [Spaces across accounts](#spaces-across-accounts)
  - [Panels and composers are bound to a context](#panels-and-composers-are-bound-to-a-context)
  - [Choosing send-as](#choosing-send-as)
  - [Never sending from the wrong account](#never-sending-from-the-wrong-account)
  - [Notifications and unread counts](#notifications-and-unread-counts)
  - [No side effects across accounts](#no-side-effects-across-accounts)
- [Encryption per account](#encryption-per-account)
  - [Settings fixed when the Client is built](#settings-fixed-when-the-client-is-built)
  - [Cross-signing bootstrap](#cross-signing-bootstrap)
  - [Recovery and key backup](#recovery-and-key-backup)
  - [Verification](#verification)
  - [Dehydrated devices](#dehydrated-devices)
  - [Excluding insecure devices (MSC4153)](#excluding-insecure-devices-msc4153)
  - [Shields](#shields)
- [Sharing room keys between own accounts](#sharing-room-keys-between-own-accounts)
  - [Why a copied key works](#why-a-copied-key-works)
  - [Route 1: MSC4268 history sharing on invite](#route-1-msc4268-history-sharing-on-invite)
  - [Route 2: in-process export and import](#route-2-in-process-export-and-import)
  - [Route 3: m.forwarded_room_key across users (not viable)](#route-3-mforwarded_room_key-across-users-not-viable)
  - [The same user ID logged in twice](#the-same-user-id-logged-in-twice)
  - [The key-share policy](#the-key-share-policy)
  - [Executing a share](#executing-a-share)
  - [When shares run](#when-shares-run)
  - [Trust and provenance display](#trust-and-provenance-display)
  - [History visibility and shared_history](#history-visibility-and-shared_history)
  - [Linkability and blast radius](#linkability-and-blast-radius)
  - [Tor accounts](#tor-accounts)
  - [Key backup of shared keys (Q9)](#key-backup-of-shared-keys-q9)
  - [Strict trust (Q10)](#strict-trust-q10)
  - [Revocation](#revocation)
- [Cross-verifying own accounts (optional, off)](#cross-verifying-own-accounts-optional-off)
- [Timing linkage (D11)](#timing-linkage-d11)
- [Settings introduced here](#settings-introduced-here)
- [Open questions](#open-questions)

## Account model

A **local account** is one Matrix session on this machine: one user ID,
one device, one `matrix_sdk::Client`, identified locally by its
`acct-id`. Every account is live at the same time. Each is owned by its
own **account actor** on kyubi's tokio runtime
([architecture.md](architecture.md#runtimes-and-threads)). There is no
"current account". The UI always names the account that a panel,
composer, notification or action belongs to.

**Status: decided ([D4][dr]).** One `Client` per account, each with its
own store directory, store key, HTTP client and sync service. matrix-sdk
has no process-global mutable state outside tests, and Element X Android
has shipped this model for live multi-account since v26.10.0
([research/matrix-sdk.md §2, §11](research/matrix-sdk.md)).

### The account registry and acct-ids

`<data>/accounts.enc` is the registry
([architecture.md](architecture.md#on-disk-layout)). It maps each
`acct-id` (`acct-` followed by a random UUID) to the fields below:
identity (the label), homeserver, network policy, order and `enabled`,
and nothing else. Everything else about an account that the user can
change, such as its marker colour, is an account-scope setting in
`<config>/accounts/<acct-id>/settings.*`
([configuration.md](configuration.md#account)). Those settings stay on
the machine: settings sync, which would carry them in account data under
a kyubi namespace ([Q18](open-questions.md#for-the-user)), is off by
default, and turning it on says in the UI that the homeserver will learn
the client's name ([D23][dr],
[configuration.md](configuration.md#optional-settings-sync-one-encrypted-blob)).
Nothing on disk is named with an MXID, room ID or homeserver name
([D23][dr]). The registry holds no client or device name either, because
kyubi sets none on the wire by default ([D23][dr]); a device name the
user typed lives on the homeserver and is read from it.

| Field | Meaning | Status |
|---|---|---|
| `label` | Display label shown in every account marker. It defaults to a neutral "Account N", with N the next free number, so the user ID never reaches the registry unless the user types it, though the registry is sealed (D32) in any case. The marker shows the user ID from the session beside the label where the account must be identified, as in the composer header ([privacy-and-security.md](privacy-and-security.md#at-rest), [Q22](open-questions.md#for-the-user)). | decided (spine); the default is proposed |
| `homeserver` | The homeserver URL resolved at login. It names the server, so the registry is sealed at rest ([D32](architecture.md#decision-records)). | decided (spine) |
| `network.*` | The account's network policy (`network.policy`: `tor`, `tor-external`, `proxy` or `direct`, [D6][dr]) and its fields `network.tor.external_socks` (for `tor-external`) and `network.proxy.url` (for `proxy`). A `proxy` account always uses the URL the user entered. kyubi never takes a proxy from the OS or the environment ([D20][dr]): there is no field or setting for a system proxy, and `kyubi-net` gives every client either one explicit `Proxy::all` or `no_proxy()` ([privacy-and-security.md](privacy-and-security.md#network-policies)). These are registry fields, not settings. | decided (spine, [D6][dr], [D20][dr]); the field names are provisional |
| `order` | Position in account lists and filters. | proposed; in the spine's layout |
| `enabled` | `false` pauses the account: its actor is not started and nothing is sent. | proposed; in the spine's layout |
| `profile` | The profile the account belongs to ([D37](architecture.md#decision-records)); `default` until profiles can be chosen. | decided (D37) |

The user ID, device ID and tokens are not in the registry. They live in
the serialized session in the OS keyring, under the `acct-id`, or in
`session.enc` when the session is too large for the keyring ([D14][dr]).
The registry is written atomically (write to a temporary file, then
rename). A registry entry without a keyring entry is a **locked**
account ([States](#states)).

*Built, 2026-11-30 (M2):* `kyubi_matrix::storage::Registry`, sealed as
[privacy-and-security.md](privacy-and-security.md#kyubis-state-files)
describes. The document is JSON:
`{"version": 1, "accounts": [{"acct", "label", "homeserver", "network": {"policy": ...}, "order", "enabled", "profile"}]}`.
`network` holds the policy as `direct`, `proxy` with `url`, `tor`, or
`tor-external` with `external_socks`. `AcctId` (in
`kyubi_matrix::storage`) displays as `acct-` and a hyphenated v4 UUID.
The module reads and writes the registry and decides nothing: allocating
labels and order, and what to do with an unreadable file, are left to
the caller.

*Written, 2026-12-01 (M3):* `kyubi_matrix::storage::AccountBook` opens
the state key and the registry at startup as the core's
`state_key_action` answers (ST-8). A registry whose key is gone is
renamed to `accounts.enc.set-aside-<n>` untouched and a fresh one is
started; a registry that does not open under its own key stops startup
instead of being replaced. Every password login records its account once
the session is stored, labelled "Account N" with N from
`next_account_label` (ST-6), ordered by `next_order` (ST-7), and in the
profile of the window it was added from (D37). One lock serializes the
writes. `profile` was added without a version bump: a registry written
before it reads every account into `default`. `kyubi` passes the
registry's homeservers to the automation gate as the root's stored
accounts (AG-1). Accounts are not restored at startup yet
([Restoring at startup](#restoring-at-startup)).

### What each account owns

**Status: decided ([D4][dr], [D6][dr], [D14][dr])** except where marked.

| Resource | Where | Notes |
|---|---|---|
| `matrix_sdk::Client` | account actor | Owns the `OlmMachine`, event cache and send queue. |
| State and crypto stores | `<data>/accounts/<acct-id>/sdk/` | `matrix-sdk-state.sqlite3`, `matrix-sdk-crypto.sqlite3`. Two accounts never share a directory ([research/matrix-sdk.md §2](research/matrix-sdk.md)). |
| Event-cache and media stores | `<cache>/accounts/<acct-id>/` | Placed there through the `cache_path` argument of `sqlite_store_with_config_and_cache_path`, which opens these two stores under the cache path with the same config and key *[source]* ([builder/mod.rs L333, L832–849](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/builder/mod.rs#L333)). |
| Store key | OS keyring, `acct-id`; `<data>/keys.enc` where no keyring exists | A random 32-byte key passed through `SqliteStoreConfig::key` ([D14][dr]). |
| Serialized session | OS keyring, `acct-id`; `<data>/accounts/<acct-id>/session.enc` when it does not fit the keyring | `Client::session()` serialized. Rewritten on every token refresh. Whether a session fits Windows Credential Manager's 2,560-byte limit is [Q37](open-questions.md#settled-by-a-test-or-prototype). |
| `reqwest::Client` | built by `kyubi-net::make_http_client(EgressPermit)` | One per account, so connection pools and TLS session caches are never shared. For Tor accounts it also has its own SOCKS credentials and so its own isolated arti client ([D6][dr], [research/tor-privacy.md §5](research/tor-privacy.md)). |
| `SyncService`, `RoomListService`, open `Timeline`s, `SpaceService`, `ThreadListService` | account actor | One of each per account ([D4][dr]). |
| kyubi's own encrypted caches | `<data>/accounts/<acct-id>/media/` | Keyed by (account, mxc). No GPUI image-cache entry is shared between accounts ([research/tor-privacy.md §5](research/tor-privacy.md)). How the media fetcher keys its caches and never falls back to unauthenticated media is [Q73](open-questions.md#settled-by-a-test-or-prototype). |
| Key-share ledger and temporary files | `<data>/accounts/<acct-id>/keyshare/`, with `tmp/` for the export file while a share runs | The ledger is encrypted and is not a cache ([Executing a share](#executing-a-share)). |
| Account-scope settings | `<config>/accounts/<acct-id>/settings.*` | Includes the account's space and room tables ([configuration.md](configuration.md#scopes)). |
| Log span | every tracing span of the actor carries `acct-id`, never the MXID | |

### Building an account's Client

**Status: proposed** (the shape follows from [D4][dr], [D6][dr],
[D13][dr], [D14][dr] and [D23][dr]). Every account's `Client` is built
by one function in `kyubi-matrix`, so the per-account settings below
cannot drift between call sites. The same function builds the onboarding
`Client` of [Adding an account](#adding-an-account). The stage of the
egress decision ([D16][dr]), onboarding or account, is an input to the
`kyubi-net` client it is given, and under `tor` and `tor-external` it
decides between the attempt's throwaway slot and the account's own slot.

```rust
// kyubi-matrix (planned). Builder methods are matrix-sdk 0.20.0's.
let http = kyubi_net::make_http_client(&acct, &acct.network)?; // UA "matrix-rust-sdk" (D23); one Proxy::all or no_proxy() (D20)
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

Notes, each checked in
[builder/mod.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/builder/mod.rs)
*[source]*:

- The builder defaults are `SlidingSyncVersionBuilder::Unstable`,
  refresh-token handling off, `TrustRequirement::Untrusted`, the default
  `CollectStrategy` (`AllDevices`), share-history-on-invite on, the
  event cache on, and threading support off (`ClientBuilder::new`,
  L150–196). kyubi overrides every one of these except the event cache,
  which timelines and the room list's latest events need.
- `http_client()` makes the builder ignore its own proxy, user-agent and
  certificate settings, so they are set in `kyubi-net`
  ([research/tor-privacy.md §1.3](research/tor-privacy.md)). There each
  client gets exactly one `Proxy::all` (Tor or the user's proxy URL) or
  calls `no_proxy()`, so reqwest never reads an environment or system
  proxy ([D20][dr]). `kyubi-net` also sets the User-Agent explicitly to
  `matrix-rust-sdk`, the value the SDK's own client sends
  (`HttpSettings::make_client`,
  [http_client/native.rs L242](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/http_client/native.rs#L242)
  *[source]*), with no version or OS. A test compares it with that value
  in the pinned SDK source, so an SDK bump that changes it is noticed.
  TLS and the other headers stay as matrix-sdk's default feature set
  produces them ([D23][dr], [Q105](open-questions.md#for-the-user)).
- The recipient strategy and decryption settings exist only as builder
  methods (L560, L567). `Client::decryption_settings()` is a getter. A
  change to either therefore restarts the account actor with a rebuilt
  `Client`, from the same store.

### Store configuration with many accounts

**Status: proposed.** Each account opens four SQLite stores.
`SqliteStoreConfig::new` sizes each store's connection pool at
`max(2, physical_cpus * 4)`. On an 8-core machine that is up to 32
connections per store and 128 per account *[source]*
([matrix-sdk-sqlite lib.rs L126](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-sqlite/src/lib.rs#L126)).
`SqliteStoreConfig::with_low_memory_config` (L147) sets one connection
per physical core, a 500 KB page cache (`cache_size(500_000)`) and a 2
MB journal limit (`journal_size_limit(2_000_000)`).

kyubi uses `with_low_memory_config` for every account by default. The
application-scope setting `accounts.store_profile` (`low-memory` | `default`) lets a
single-account user choose the SDK default. A change takes effect when
the account actor restarts. Under `with_low_memory_config`, a debug
build measured on 2026-12-01 grew by about 8 MiB of private bytes and 82
handles with its first account and by about 4 MiB and 39 handles with
its second, both with tiny rooms; the default profile, optimized builds
and large accounts are not measured yet
([Q33](open-questions.md#settled-by-a-test-or-prototype), partly
answered).

The SDK's default cross-process store lock
(`CrossProcessLockConfig::MultiProcess`, holder `"main"`) stays as it
is. kyubi runs one process per data directory and takes a
single-instance lock on `<data>` at startup, so two kyubi processes
never sync the same account.

## Account lifecycle

### States

**Status: proposed.** Each account actor publishes one state value. The
UI shows it in the account's marker and in the account manager view.

```mermaid
stateDiagram-v2
    [*] --> Locked: keyring entry missing or locked
    [*] --> Starting: registry entry, session restored
    Locked --> Starting: unlocked
    Starting --> WaitingForTor: network policy tor
    WaitingForTor --> Syncing: bridge ready
    Starting --> Syncing: direct or proxy
    Starting --> Unsupported: no MSC4186 (D13)
    Syncing --> Offline: network error
    Offline --> Syncing: retry
    Syncing --> Paused: user pauses
    Paused --> Starting: user resumes
    Syncing --> SoftLoggedOut: UnknownToken, soft_logout
    SoftLoggedOut --> Syncing: re-authenticated, same device
    Syncing --> SignedOut: UnknownToken, hard
    SignedOut --> [*]: removed or logged in again as a new device
```

`Starting` includes the random start delay at application startup
([D11][dr]). A paused account sends nothing at all: no sync, no
receipts, no presence, no backup uploads.

Two transitions are not settled. `Starting` builds the `Client`, and the
build's sliding-sync discovery needs the network, so how an account
restores and shows its cached rooms while offline is
[Q71](open-questions.md#settled-by-a-test-or-prototype). `Offline` back
to `Syncing` can use `SyncService`'s offline mode, which brings every
account back within about a second and so defeats [D11][dr]'s
independent delays, or restart each actor after its own random delay
([Q72](open-questions.md#settled-by-a-test-or-prototype)).

### Adding an account

**Status: proposed**, constrained by [D6][dr], [D13][dr], [D16][dr] and
[D23][dr]. The device-name and client-metadata rules below are decided
([D23][dr]); whether a derived name can be cleared after OAuth is open
([Q12](open-questions.md#settled-by-a-test-or-prototype)).

The order of steps matters, because the first network request must
already go through the network policy the user chose. Requests made
before the account exists are the egress decision's onboarding stage
([D16][dr]); the running account's requests are its account stage.

1. **Network policy first.** The add-account view asks for the
   homeserver (server name or URL) and the network policy before
   anything touches the network. Discovery runs when the user submits
   the server name, never per keystroke. kyubi mints the `acct-id`,
   creates the store directories, generates the store key into the
   keyring and builds an onboarding `Client` with the function in
   [Building an account's Client](#building-an-accounts-client). Its
   HTTP client is the `kyubi-net` client for the onboarding stage: under
   `tor` and `tor-external` a throwaway slot, registered for this one
   attempt with random credentials of its own, and under `proxy` and
   `direct` the user's proxy or the direct route. Server discovery, the
   `/versions` check and the whole login of step 3 therefore run under
   the chosen policy, and over Tor a failed attempt is not linked to the
   account that is later created ([D6][dr],
   [privacy-and-security.md](privacy-and-security.md#network-policies),
   egress property EG-12 in
   [verification.md](verification.md#the-egress-route)).
2. **Server check.** `VersionBuilder::Discover` runs at build time. A
   server without simplified sliding sync gets the "server not
   supported" state before the user types any credentials ([D13][dr],
   [Q7](open-questions.md#settled-by-a-test-or-prototype)).
3. **Login method**, chosen from what the server offers:
   - **Password**: `client.matrix_auth().login_username(id, password)`.
     By default kyubi sends no `initial_device_display_name`, so the
     device has no name ([D23][dr]). It calls
     `.initial_device_display_name(name)` only when the user typed a
     name, or picked one from the verified generator, after the spec's
     warning that device names are public. The SDK sends a name only
     when that method is called
     ([research/matrix-sdk.md §5, §6](research/matrix-sdk.md)). On
     Synapse, login is the only moment a device can be left with no
     name: a later rename cannot return it to none, and an empty name is
     stored and returned to key queries, which makes it distinctive
     ([privacy-and-security.md](privacy-and-security.md#user-agent-and-device-display-names)).
   - **OAuth 2.0** (MSC3861, spec v1.15):
     `client.oauth().login(redirect_uri, None, Some(registration_data), None)`,
     then `.build()`. kyubi opens the system browser on the URL and
     finishes with `finish_login(UrlOrQuery)`. The redirect URI is a
     loopback listener. `ClientMetadata` is the minimum the server
     accepts ([D23][dr]): no `client_name`, never a `logo_uri`, and a
     `policy_uri` or `tos_uri` only if a server requires one. The spec
     and MAS require a `client_uri`, so it stays; it is the residual
     fingerprint, and its host depends on
     [Q18](open-questions.md#for-the-user)
     ([privacy-and-security.md](privacy-and-security.md#oauth-client-metadata)).
     The authorization server may derive a device name from the browser
     (MAS does), so the first request of the rebuilt `Client` in step 5
     clears that name where the server allows it ([D23][dr]). Setting an
     empty string is not clearing, for the reason given under password
     login. Whether any server lets a client clear the name is
     [Q12](open-questions.md#settled-by-a-test-or-prototype). If the
     user typed a name, or picked a generated one, after the spec's
     warning, that request sets it instead with
     `client.rename_device(device_id, name)`. For a Tor account the
     browser step leaves Tor: kyubi offers the QR login below, or shows
     the URL to copy into Tor Browser. Tor Browser cannot deliver the
     loopback redirect to kyubi, so the user pastes the final URL back
     ([privacy-and-security.md](privacy-and-security.md#login-without-leaving-tor);
     [Q36](open-questions.md#settled-by-a-test-or-prototype), answered
     from source on 2026-12-01).
   - **QR login** (MSC4108; OAuth servers only):
     `client.oauth().login_with_qr_code(Some(&registration_data)).generate()`
     shows a QR code that an already signed-in device scans.
     `.scan(&QrCodeData)` is there for machines with a camera. The
     rendezvous goes through the onboarding `Client`'s HTTP client, the
     attempt's throwaway slot under Tor, so it stays inside Tor like the
     rest of the login
     ([research/tor-privacy.md §2.2](research/tor-privacy.md),
     [privacy-and-security.md](privacy-and-security.md#network-policies)).
     The new device receives the E2EE secrets from the granting device
     and starts verified. MSC4108 is still open and MSC4388 was accepted
     on 2026-11-18. Support is probed per server with
     `oauth().msc_4388_rendezvous_server_supported()`, and the method is
     a gated feature ([features-and-mscs.md](features-and-mscs.md)).
   - **Legacy SSO**: `login_sso`, behind matrix-sdk's `sso-login`
     feature, which starts a local redirect server. It has the same
     browser caveat as OAuth. Like password login it sends no
     `initial_device_display_name` unless the user chose a name after
     the spec's warning ([D23][dr]).
4. **Persist.** The serialized session goes to the keyring (or to
   `session.enc`), then the registry entry is written, with the next
   free "Account N" as its label unless the user typed one. If the
   process dies in between, the next start finds an orphan store
   directory with no registry entry and deletes it.
5. **Rebuild on the account's own route.** kyubi drops the onboarding
   `Client` and builds the account's `Client` from the same store
   directories, with the `kyubi-net` client for the account stage: under
   `tor` and `tor-external` that is the account's own slot. It restores
   the session it just obtained with `restore_session`, as at startup,
   and `kyubi-net` drops the throwaway slot with the helper message
   `remove_client`
   ([privacy-and-security.md](privacy-and-security.md#the-kyubi-tor-helper)).
   Every later request, the [D23][dr] clearing or renaming of an OAuth
   device's name included, therefore leaves on the account's own route,
   and a running account never uses a throwaway slot (EG-12;
   [privacy-and-security.md](privacy-and-security.md#network-policies)).
6. **Privacy defaults before the first sync**: presence offline, private
   receipts, no typing notices
   ([privacy-and-security.md](privacy-and-security.md)).
7. **Encryption setup**
   ([Encryption per account](#encryption-per-account)).
8. **Start the actor.** A newly added account starts at once. The random
   start delay applies at application startup, when several accounts
   would otherwise come online together ([D11][dr]).

Two registry entries may hold the same user ID only if the user logs in
twice on purpose. The add-account view warns when the user ID is already
present
([The same user ID logged in twice](#the-same-user-id-logged-in-twice)).

### Restoring at startup

**Status: proposed.** For each enabled registry entry, in random order
and after an independent random delay ([D11][dr]). `kyubi-core` computes
the order and every delay from two inputs: a random seed that `kyubi`
draws from the OS, and `privacy.timing.startup_delay_max_secs` (default
30). The shell only waits ([D15][dr],
[Timing linkage](#timing-linkage-d11)). Then:

1. Read the store key and the serialized session from the keyring, or
   the session from `session.enc`. If either is missing or the keyring
   is locked, the account is `Locked`. Its panels show a locked
   placeholder, with an unlock action (the Argon2id passphrase fallback
   of [D14][dr]) and a "log in again" action, which creates a new device
   and replaces the old store, since the old crypto store cannot be
   opened without its key.
2. Build the `Client` exactly as step 5 of
   [Adding an account](#adding-an-account) rebuilds it, from the same
   directories and with the account-stage `kyubi-net` client. The
   build's sliding-sync discovery needs the network, so how an account
   restores while offline is
   [Q71](open-questions.md#settled-by-a-test-or-prototype).
3. `client.restore_session(session)` (client/mod.rs L1848).
4. Start `SyncService` and `RoomListService` and replay the saved
   layout's panels for that account.

### Token refresh and server-side sign-out

**Status: proposed.** The actor subscribes to
`client.subscribe_to_session_changes()` (client/mod.rs L4055).
`SessionChange` has two variants *[source]* (L190):

- `TokensRefreshed`: write the new `Client::session()` to the keyring at
  once. A lost refresh token signs the account out.
- `UnknownToken(UnknownTokenErrorData)`: the server no longer accepts
  the access token. `UnknownTokenErrorData` is a non-exhaustive struct
  with one field, `soft_logout: bool` *[source]*
  ([ruma-common 0.21.0 api/error/kind.rs L685–695](https://docs.rs/crate/ruma-common/0.21.0/source/src/api/error/kind.rs),
  the only release matching ruma 0.18.0's `^0.21.0` requirement on
  crates.io on 2026-11-29; matrix-sdk 0.20.0 depends on ruma 0.18.0).
  With `soft_logout` true the account moves to `SoftLoggedOut`, and
  re-authenticating with the same device ID keeps the device and its
  keys. Otherwise it moves to `SignedOut`. Either way, the account's
  panels stay readable from the local store until the user removes the
  account or logs in again.

**The transition is a `kyubi-core` decision ([D15][dr]; proposed).** It
lives in `kyubi-core::account_state`, as one function over plain data:

```rust
// kyubi-core::account_state (planned). Plain Rust shown; the Verus specs live with it.
pub fn after_unknown_token(current: AccountState, soft_logout: bool) -> AccountState;
```

`AccountState` is the plain enum of the [States](#states) diagram. The
function is total over every state, not only `Syncing`, because the
error can arrive from any request that carried the access token,
including one in flight when the account went `Offline` or was paused.
Its property: the result is `SoftLoggedOut` exactly when `soft_logout`
is true and `current` is not `SignedOut`, and `SignedOut` in every other
case. So the answer is never a state that syncs or sends, and a hard
sign-out is never turned back into a soft one. The diagram draws only
the edges from `Syncing`, the usual source.

The actor's part is a sans-IO step ([D18][dr]): on
`SessionChange::UnknownToken` it converts the SDK value into the
`soft_logout` flag, passes it with its current state to
`after_unknown_token`, and carries out the answer. It stops its sync and
send paths and publishes the new state. No shell code chooses between
`SoftLoggedOut` and `SignedOut`. Documents that cite the transition,
such as [verification.md](verification.md) and
[implementation/matrix-sdk.md](implementation/matrix-sdk.md), point
here.

### Removing an account

**Status: proposed.** "Remove account" signs this device out and deletes
everything kyubi holds for the account.

1. **Key-loss check.** If
   `client.encryption().recovery().is_last_device()` is true and
   recovery is not set up, the dialog says that encrypted history
   becomes unreadable everywhere, and offers to set up recovery first.
2. `client.logout()` (client/mod.rs L1928). It uses the account's
   authentication API: matrix-auth logout, or OAuth token revocation.
3. **Close the account's panels.** In every open window, `kyubi-ui` runs
   the workspace edit `close_account(acct-id)`. It closes every panel
   bound to that one account, removes the account's entries from the
   closed-panel and jump lists, and empties undo and redo, so nothing
   brings back a panel of the removed account
   ([ui-and-keyboard.md, Edit operations](ui-and-keyboard.md#edit-operations);
   property LT-32 in
   [verification.md](verification.md#1-workspace-and-layout-tree)).
   Panels that show all accounts, such as the navigator's all-accounts
   view, stay and drop the account's entries.
4. Stop the actor and close the `Client`.
5. Delete `<data>/accounts/<acct-id>/` (stores, caches, key-share ledger
   and `session.enc`), `<cache>/accounts/<acct-id>/`, and the account's
   keyring entries or its keys in `<data>/keys.enc`.
6. Ask whether to keep or delete `<config>/accounts/<acct-id>/`.
   Deleting is the default. Keeping lets the user re-add the account
   later with the same settings, by moving the folder to the new
   `acct-id`.
7. Other accounts' key-share ledgers keep their entries naming the
   removed `acct-id`. Their badges read "your removed account" from then
   on ([Trust and provenance display](#trust-and-provenance-display)).
8. Delete the registry entry.

"Forget locally" does steps 3–8 without step 2. It exists for a
homeserver that is gone or unreachable. The dialog says that the device
stays on the server until another client removes it.

### Signing out everywhere

**Status: proposed.** "Sign out everywhere" applies to one account and
is never fanned out to several ([D11][dr]). It ends every session of
that account, then removes the account from kyubi.

- **Password accounts.** List devices with `client.devices()`, then
  `client.delete_devices(&others, auth)` (L3529). The first call returns
  a UIA challenge, and kyubi asks for the password. The account's
  dehydrated device, if any, is deleted with
  `dehydrated_devices().delete()`. Then
  [remove the account](#removing-an-account).
- **OAuth accounts.** Sessions are managed by the authorization server.
  kyubi opens its account-management URL with the sessions-list action
  (`AuthorizationServerMetadata::account_management_url_with_action()`,
  per the
  [OAuth module docs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/authentication/oauth/mod.rs#L137)),
  in the browser, with the same Tor caveat as login. Then it removes the
  account.

## Several accounts in one window

The interaction design follows SchildiChat Revenge: one merged room
list, filterable by account, and every room-list entry, panel and
composer marked with its account
([research/prior-art.md Part 1, lesson 1](research/prior-art.md)). The
keymap, layout and view details are in
[ui-and-keyboard.md](ui-and-keyboard.md). This section fixes the rules
those views follow.

### Account markers

**Status: proposed.** Each account has a marker made of its `label`
(from the registry), its colour, an optional short tag and its avatar.
The colour is the account-scope setting `accounts.marker_color`
([configuration.md](configuration.md#account)). The tag is a 1–3
character text, the account-scope setting `accounts.marker_tag`. Neither
is stored in `accounts.enc`. The avatar is fetched through that
account's own HTTP client, by the media fetcher of
[Q73](open-questions.md#settled-by-a-test-or-prototype). Colour is never
the only signal: wherever a marker appears, its tag or label appears as
text too, so the marker works in high-contrast themes and for
colour-blind users.

**Default colours (proposed).** The palette is fixed and has eight
colours. Each name maps to one of the theme's accent tokens, so every
theme, light, dark and high contrast included, gives it its own value
([ui-and-keyboard.md](ui-and-keyboard.md#themes-and-appearance)):

| Position | Name | Theme token |
|---|---|---|
| 0 | `blue` | `account_1` |
| 1 | `orange` | `account_2` |
| 2 | `teal` | `account_3` |
| 3 | `magenta` | `account_4` |
| 4 | `green` | `account_5` |
| 5 | `purple` | `account_6` |
| 6 | `gold` | `account_7` |
| 7 | `slate` | `account_8` |

The names are proposed. There is no red, so that a marker is never
mistaken for a red shield ([Shields](#shields)). A theme should give
neighbouring positions clearly different hues, because the default
assignment puts them on accounts next to each other in the order.

`accounts.marker_color` defaults to `auto`. `kyubi-core` resolves `auto`
for each account from the registry's `order` alone ([D15][dr]): the
account at position *i*, counting from 0, gets the palette colour at
position *i* mod 8. A new account takes the next position, so the first
eight accounts get eight different colours, and accounts next to each
other in the order always differ. The user can change the colour in the
account manager or the account's settings file, by setting a palette
name. That value replaces `auto` and pins the colour. An `auto` colour
follows the order, so it changes when the user reorders accounts or
removes one earlier in the order. From a ninth `auto` account on,
colours repeat, and the tag and label keep the markers apart.

A marker appears on every room-list entry, every panel's tab and header,
every composer, every notification (by default), every verification
prompt, every invite, and every command-palette entry whose action
applies to one account.

Built (M3, 2026-12-01): the `auto` colour is the verified
`kyubi_core::markers::marker_colour` (MK-1), and the navigator, timeline
headers and composers draw colour, tag and label as
[ui-and-keyboard.md](ui-and-keyboard.md#account-identity-markers)
describes. Panel tabs, notifications and the rest come with their views.

### The merged room list

**Superseded, 2026-12-01, by [D38](architecture.md#decision-records).**
Kyubi browses rooms with the navigator: an account rail, space tabs and
a room tree, for one account or for every account of the profile. In the
all-accounts view a room joined by two accounts is listed once per
account, each entry carrying its account's marker; nothing is folded.
The text below is kept as the earlier design's record.

**Status: proposed.** The room-list view merges the `RoomListService`
streams of all syncing accounts. Each account's stream stays separate in
`kyubi-matrix`. `kyubi-ui` applies each account's `VectorDiff`s to its
own segment. The combined order (by recency by default, or a custom
sort), the account filter and the folding of shared rooms into one entry
are `kyubi-core` decisions over plain entry keys: `acct-id`, room ID,
recency timestamp, unread counts ([D15][dr]). `kyubi-ui` renders the
order the core returns.

- **The account filter** is either "All accounts" (the default) or one
  `acct-id`, saved per room-list panel and shown in its header. `a` and
  `shift-a` cycle it: all, then each account in registry order
  ([ui-and-keyboard.md](ui-and-keyboard.md#roomlist)). There is no
  multi-account selection.
- **Linked filters.** An account list linked to the room list by a
  filter link also selects an account. When the panel's own filter names
  an account, it overrides the linked selection instead of intersecting
  with it, so cycling `a` never empties the list by accident. With the
  own filter on "All accounts", the linked selection applies
  ([ui-and-keyboard.md](ui-and-keyboard.md#navigation-panels-and-links)).
  Combining the two is part of the `kyubi-core` decision.
- **Where each filter runs.** The resulting account filter is the
  `filter` input to the core merge: every context whose account passes
  it appears in exactly one entry, and no other context does (RL-1 in
  [verification.md](verification.md#14-room-list)). The other filters
  (unread, DMs, favourites, space, fuzzy name) map onto the SDK's
  room-list filters and run per account before the merge
  ([research/matrix-sdk.md §3](research/matrix-sdk.md)).
- **A panel bound to one account** is different from a filter: its
  context names one account, which gives the classic one-account layout
  as a tiling choice rather than a mode. An account-list filter link to
  it fails with `Incompatible`, and removing the account closes it
  ([Removing an account](#removing-an-account)).
- Invites carry the invited account's marker in bold, because accepting
  an invite as the wrong account is hard to undo.

### A room joined by two local accounts

**Status: proposed.** Rooms are always seen through an account
(glossary: *context*). When two local accounts are joined to the same
room ID, the room list shows **one entry with a chip per account**. Each
chip carries that account's unread and highlight counts. Opening the
entry opens the context of the account most recently used for that room
on this machine, which `kyubi-core` picks from the per-account last-use
times. Those times are kept in session state, not in config files. A
modifier on open, or the `room_list::OpenAs` action, picks the account
explicitly. D38 replaced this with one entry per (account, room) context
([Q16](open-questions.md#for-the-user), answered 2026-12-01).

Each account's timeline of the shared room is its own. The two may
differ: membership history, what each can decrypt, and the receipts each
has sent. kyubi never shows one account's timeline under the other
account's marker.

### Spaces across accounts

**Status: proposed.** As in SchildiChat Revenge, a space with the same
room ID joined by several local accounts appears once in the space bar.
Its children are the union of the children each account sees through
`SpaceService`. A child room carries the marker of every account joined
to it. Space edits (`add_child_to_space`, `remove_child_from_space`) are
actions in one context, and kyubi asks which account performs them,
offering only accounts with the needed power level. The union of
children and the power-level check are `kyubi-core` decisions over the
power levels and child lists each actor reports.

### Panels and composers are bound to a context

**Status: proposed; the binding itself is in the spine's data flow.**
Every timeline, thread, member list and composer panel holds an
immutable context `(acct-id, room)`. The panel header shows the account
marker and the room name. Moving focus between panels never changes a
panel's context. Splitting a panel copies its context. Every action
dispatched from a panel carries the context explicitly, as the
`acct-id`. No action reads an ambient "current account" from anywhere.

### Choosing send-as

**Status: proposed.** In a room joined by several local accounts, the
composer header shows "Sending as" with the full marker: the tag where
one is set, the label and the user ID. The `composer::SwitchAccount`
action cycles through the local accounts joined to that room. Switching
does not relabel the composer. It
**re-opens the panel in the other account's context**: that account's
timeline, its draft and its read state. What the user sees is then
exactly what the sending account sees, including what it can decrypt. A
non-empty draft stays with the account it was written in. Carrying it
over takes an explicit confirmation.

### Never sending from the wrong account

**Status: proposed.** The rules below are layered, so that no single bug
sends from the wrong account.

1. **Binding.** A send command carries the composer's `acct-id`. It goes
   only to that account's actor. The send-as check is a `kyubi-core`
   function ([D15][dr]). The actor passes it the command's `acct-id` and
   room, its own `acct-id`, and its account's membership in the room.
   The check returns a send permit bound to that (account, room), or a
   refusal when the `acct-id` is not the actor's own or the room is not
   joined. The permit is a capability token like the key-share permit:
   private fields, no public constructor. The actor's send path takes
   one by value, so it cannot send without the check.
2. **No cross-context composition.** Reply, quote, edit and react act
   only on events from the same context. The send-as check refuses a
   relation whose target event belongs to another context. "Reply as
   another account" re-opens the target event in the other account's
   context first.
3. **Forwarding.** Forwarding from context A to a room through account B
   shows B's marker in the picker. Media is
   **re-uploaded through B's client** with fresh encryption keys.
   Reusing A's `mxc://` URI, or A's file key, would tie B's message to
   A's upload.
4. **Confirm-before-send.** The setting `composer.confirm_send`
   (`never` | `first-in-session` | `always`) requires a confirmation
   that names the account. It is off by default and meant for accounts
   the user labels sensitive. Whether a given send needs the
   confirmation, from the resolved value and whether this session has
   already confirmed one, is part of the `kyubi-core` send-as check.
5. **Visual difference.** The composer's border uses the account's
   resolved marker colour (`accounts.marker_color`, with `auto` resolved
   as in [Account markers](#account-markers)), and its placeholder text
   names the label.

### Notifications and unread counts

**Status: proposed.** Each account produces its own notifications from
its own sync. Desktop registers no pushers
([research/tor-privacy.md §4](research/tor-privacy.md)). The
notification policy for an event is the setting resolved for its context
(account, room) ([architecture.md](architecture.md#data-flow)). Whether
a notification is shown, what it contains, the totals and the
deduplication below are `kyubi-core` decisions over the resolved
settings and plain event facts ([D15][dr]). The shell posts what the
core returns.

- **Per account.** Unread and highlight counts come from each account's
  own room data. Each account has its own mute and do-not-disturb, set
  at account scope.
- **Totals.** The window title and taskbar badge show the sum of
  highlight counts over accounts that are not muted. Hovering the badge,
  or opening the account manager, breaks the total down by account.
- **OS notifications** show the account label by default
  (`notifications.show_account`). The body follows the privacy defaults:
  no content for encrypted rooms
  ([privacy-and-security.md](privacy-and-security.md)). Activating a
  notification opens the panel in the notifying account's context.
- **Deduplication.** When two local accounts receive the same event
  (same event ID in a shared room), kyubi shows one notification with
  both markers. The deduplication is local and sends nothing.
- **Own accounts.** Events sent by another local account's user ID do
  not notify by default (`notifications.from_own_accounts: false`).
  Mentions of one local account by another follow the same setting.

### No side effects across accounts

**Status: proposed ([D11][dr]).** An action in one context has no
automatic effect in another.

- Reading a shared room in A's context does not mark it read for B.
- Receipts and typing notices go only from the focused panel's account
  ([D11][dr]). Which account may send one is a `kyubi-core` decision
  over the focus and the panel's context ([D15][dr]). It returns the one
  `acct-id` allowed, or none, and an actor sends a receipt only with
  that answer.
- Joining, leaving, muting or favouriting a room, and accepting an
  invite, act on one account. "Leave with all my accounts" exists only
  as an explicit action. It runs the leaves one after another, separated
  by random delays that `kyubi-core` computes
  ([Timing linkage](#timing-linkage-d11)).
- Settings at account, space and room scope belong to one `acct-id`. A
  shared room has one room table per account
  ([configuration.md](configuration.md#scopes)).

## Encryption per account

Each account is a separate cryptographic identity: its own device keys,
cross-signing keys, secret storage, recovery key and key backup. kyubi
never copies secret storage, recovery keys or cross-signing private keys
between accounts. The only crypto material that moves between accounts
is Megolm room keys, under the
[key-share policy](#the-key-share-policy).

### Settings fixed when the Client is built

**Status: proposed.** These come from the resolved account-scope
settings when the actor builds the `Client`. Their SDK types are in
[encryption/mod.rs L265](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L265)
*[source]*.

| SDK setting | kyubi default | Reason |
|---|---|---|
| `EncryptionSettings::auto_enable_cross_signing` | `true` | Every account gets an identity. Without one, MSC4268 sharing and identity-based key distribution cannot work. |
| `EncryptionSettings::auto_enable_backups` | `true` | A new device can read old history. For the interaction with key sharing, see [Key backup of shared keys](#key-backup-of-shared-keys-q9). |
| `EncryptionSettings::backup_download_strategy` | `AfterDecryptionFailure` | Downloads one key when an event fails to decrypt. `OneShot` downloads every key at once, and `Manual` is the SDK default. |
| Recipient strategy (`CollectStrategy`) | `IdentityBasedStrategy` | MSC4153 ([below](#excluding-insecure-devices-msc4153)). |
| `DecryptionSettings::sender_device_trust_requirement` | `CrossSignedOrLegacy` | MSC4153. |
| Share history on invite | on | MSC4268, [D12][dr]. |

### Cross-signing bootstrap

**Status: proposed.** After login the actor checks
`client.encryption().cross_signing_status()` and the server-side
identity:

- **No identity on the server** (a new account): cross-signing is
  bootstrapped. With `auto_enable_cross_signing` this happens at login
  for password logins. The SDK's doc comment says it otherwise needs
  MSC3967. For OAuth accounts kyubi calls
  `bootstrap_cross_signing_if_needed(auth)`, and when the server demands
  re-authentication, it opens the browser through the `m.oauth` UIA type
  (spec v1.17). kyubi then offers recovery setup at once.
- **An identity exists, and this device is not verified by it**: the
  account shows "unverified device" in its marker until the user does
  one of the following.
  1. **Verify with another device** of the same user: SAS emoji or QR
     ([Verification](#verification)).
  2. **Enter the recovery key**: `recovery().recover(key)` imports the
     cross-signing secrets and the backup key from secret storage.
  3. **Reset identity**: `recovery().reset_identity()` returns an
     `IdentityResetHandle` whose `auth_type()` says whether a password
     or the OAuth browser flow is needed. The dialog says that other
     users will see a changed identity and that old history may become
     unreadable.
- A device logged in by QR (MSC4108) receives the secrets during login
  and skips this step.

Element X Android 26.10.1 fixed "duplicate key backup and lost
cross-signing keys after adding an account"
([research/matrix-sdk.md §11](research/matrix-sdk.md)). kyubi's
integration tests add a second account to a running client and assert
that the first account's cross-signing status and backup version are
unchanged. Like every test in this document that runs against a mock or
local homeserver, they need a plain-HTTP loopback URL that the
production homeserver-URL rule refuses. They pass through the core's
harness allowlist, which leaves the rule unchanged for real accounts
([Q74](open-questions.md#settled-by-a-test-or-prototype), answered
2026-11-30).

### Recovery and key backup

**Status: proposed.** `recovery().enable()` creates secret storage and a
backup and returns the recovery key. kyubi shows the key once, with the
clipboard protections in
[privacy-and-security.md](privacy-and-security.md), and never stores it.
The actor watches `recovery().state_stream()` and shows "recovery not
set up" or "recovery incomplete" in the account marker. Before any
action that would lose keys (remove, sign out everywhere, reset
identity), kyubi checks `recovery().is_last_device()`.

Backups belong to their account. A room key that reaches account B
through a [key share](#sharing-room-keys-between-own-accounts) is
uploaded to B's backup when B has one
([Key backup of shared keys](#key-backup-of-shared-keys-q9),
[Q9](open-questions.md#settled-by-a-test-or-prototype)).

### Verification

**Status: proposed.** All verification uses the SDK's flows:
`VerificationRequest::accept`, `start_sas`, `generate_qr_code` and
`scan_qr_code`
([research/matrix-sdk.md §9](research/matrix-sdk.md)).

- **Device names (proposed).** Wherever kyubi shows a device, in a
  verification panel or a device list, a device with no display name, as
  kyubi's own devices have by default, is shown by its device ID. kyubi
  does not invent a name for it, locally or on the server ([D23][dr]).
- **Own devices.** An incoming request opens a verification panel in
  that account's context, with the account marker in its title. The
  panel may be in the background when the request arrives. Several
  accounts can have requests open at once, and a request for account A
  is never shown in a dialog that could be read as B's. On a desktop the
  QR method is "show QR" (`m.qr_code.show.v1`). Scanning needs a camera,
  which most desktops lack.
- **Other users.** `UserIdentity::request_verification()` sends the
  request in a DM room shared with that user, creating one if needed
  ([users.rs L147–153](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/identities/users.rs#L147)
  *[source]*). kyubi starts this only from a context, so the DM is
  created by the account the user chose.
- Verifying one local account from another has its own section:
  [Cross-verifying own accounts](#cross-verifying-own-accounts-optional-off).

### Dehydrated devices

**Status: proposed, default off.** A dehydrated device (MSC3814, still a
work in progress) is a virtual device that the homeserver keeps so that
senders can share keys while no real device is online
([dehydrated_devices.rs module docs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/dehydrated_devices.rs#L15)
*[source]*). The account-scope setting `encryption.dehydrated_device`
turns it on where `dehydrated_devices().is_supported()` is true and
recovery is set up.

- **Naming (decided, [D23][dr]).** kyubi gives a dehydrated device no
  name of its own: it passes `None` to `create`. The SDK cannot upload a
  dehydrated device without a display name, because `create` falls back
  to the constant `"Dehydrated device"` (L93, L367) *[source]*. That is
  the name every matrix-sdk client's dehydrated device gets, so it does
  not name kyubi.
- **Rotation (proposed).** The SDK's convenience entry point
  `start(&secret_store)` also creates each device through
  `create(None, ..)` and rotates it every seven days from the call
  (L104, L642 and `schedule_dehydration`) *[source]*, so naming is no
  longer a reason to avoid it. kyubi's design instead calls
  `rehydrate(&pickle_key)`, then `create(None, &pickle_key)`, and runs
  its own weekly rotation, offset by a random per-account delay
  ([D11][dr]) that `kyubi-core` computes from a seed. The pickle key is
  read from secret storage the same way `start()` reads it. Each account
  already calls this after its own random start delay, so whether the
  custom rotation adds anything over `start()` is to be decided, with
  the path confirmed in the SDK source, at implementation time.
- One dehydrated device per account. Signing out everywhere deletes it
  ([above](#signing-out-everywhere)).

### Excluding insecure devices (MSC4153)

**Status: proposed.** MSC4153 has been part of the spec's
recommendations since v1.18. The SDK's defaults do not apply it
([research/matrix-sdk.md §9](research/matrix-sdk.md)). The relevant
types, from source *[source]*:

- `CollectStrategy`
  ([share_strategy.rs L43](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/session_manager/group_sessions/share_strategy.rs#L43))
  has the variants `AllDevices` (the default),
  `ErrorOnVerifiedUserProblem`, `IdentityBasedStrategy` ("the
  recommended strategy", compliant with MSC4153) and
  `OnlyTrustedDevices`.
- `TrustRequirement`
  ([matrix-sdk-crypto lib.rs L137](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/lib.rs#L137))
  has the variants `Untrusted` (the default), `CrossSignedOrLegacy` and
  `CrossSigned`.

kyubi exposes them as two account-scope settings, each with a
description in the settings editor:

| Setting | Values | Default | SDK mapping |
|---|---|---|---|
| `encryption.send_to` | `verified-devices`, `cross-signed-devices`, `all-devices` | `cross-signed-devices` | `OnlyTrustedDevices`, `IdentityBasedStrategy`, `AllDevices` |
| `encryption.receive_from` | `cross-signed`, `cross-signed-or-legacy`, `any-device` | `cross-signed-or-legacy` | `CrossSigned`, `CrossSignedOrLegacy`, `Untrusted` |

Values are listed in their safety order, safest first. Both settings are
`tighten-only` across scopes: a narrower scope may only move them toward
the safe end ([configuration.md](configuration.md)). The defaults are
the MSC4153 recommendation. `cross-signed` refuses all keys obtained by
a key share ([Strict trust](#strict-trust-q10)). The settings editor
says so beside it. Mapping a value to its SDK type is boundary
conversion in `kyubi-matrix`.

### Shields

**Status: proposed.** Each encrypted timeline item gets its shield from
`EventTimelineItem::get_shield(strict)`, which returns
`TimelineEventShieldState::{Red, Grey, None}` with a
`TimelineEventShieldStateCode` *[source]*
([matrix-sdk-ui event_item/mod.rs L444, L930–980](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-ui-0.20.0/crates/matrix-sdk-ui/src/timeline/event_item/mod.rs#L444)).
The `strict` flag comes from the account-scope setting
`encryption.strict_shields` (default `false`). In strict mode, a key
from an insecure source shows red instead of grey *[source]*
(`to_shield_state_strict` and `to_shield_state_lax` in
[matrix-sdk-common deserialized_responses.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-common/src/deserialized_responses.rs)).
kyubi never hides or downgrades an SDK shield. Its own badges sit beside
the shield and never replace it
([Trust and provenance display](#trust-and-provenance-display)).

## Sharing room keys between own accounts

**The reading.** [architecture.md](architecture.md#requirements) reads
R4's "sharing session keys" as making Megolm room keys that one of the
user's local accounts holds usable by another local account, where both
are members of the room. The reading is open until the user confirms it,
and the other readings are listed there
([Q1](open-questions.md#for-the-user)). Everything below follows this
one.

**Status: proposed ([D12][dr]).** Key sharing is opt-in, local and off
by default. It uses MSC4268 on invite, and an in-process copy for rooms
both accounts already share. Keys never travel over Matrix between the
two accounts, except in MSC4268's own invite flow.

### Why a copied key works

A Megolm inbound session is bound to a room ID and to the creator's
claimed Curve25519 and Ed25519 keys, not to the recipient's user ID.
Account B can decrypt any event that account A could, provided B can
fetch the event: B is a member and the history visibility lets B see it
([research/matrix-sdk.md §10](research/matrix-sdk.md)). The key does not
make events visible. It only makes events that B can already fetch
readable.

### Route 1: MSC4268 history sharing on invite

**Status: proposed ([D12][dr]; the SDK default).** MSC4268 has been in
the spec since v1.19 ("Sharing keys between users",
[spec v1.19 client-server API](https://spec.matrix.org/v1.19/client-server-api/)).
When account A invites account B through kyubi,
`Room::invite_user_by_id` calls `share_room_history`
([shared_room_history.rs L39](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/shared_room_history.rs#L39)
*[source]*). That function does the following:

1. Returns without sharing if A has no cross-signing identity.
2. Returns without sharing if the room's *current* history visibility is
   `joined` or `invited`.
3. Downloads A's backed-up keys for the room, if it has not done so
   already.
4. Builds a `RoomKeyBundle` of the sessions flagged `shared_history`.
   The others are listed as withheld.
5. Uploads the bundle as an encrypted file to A's media repository.
6. Queries B's devices, claims one-time keys, and sends the file pointer
   to B's devices as an Olm-encrypted to-device message, using A's
   recipient strategy.

B accepts the bundle only if all of these hold
(`should_accept_key_bundle`, L149; the one-day window, L194):

- this client is the one that accepted B's invite,
- B is now joined,
- the bundle's sender is the inviter,
- the bundle arrives within one day of accepting,
- the inviter's device is at least trusted on first use
  ([research/matrix-sdk.md §9](research/matrix-sdk.md)).

Sessions received this way carry `forwarder_data`. The timeline exposes
the sharer through `EncryptionInfo::forwarder` and
`EventTimelineItem::forwarder()`.

The limits follow from that code: sharing happens only at invite time,
covers only `shared_history` sessions, needs a cross-signed inviter, and
must be accepted within a day. It does nothing for rooms both accounts
already share.

**Order of the share and the invite.** `invite_user_by_id` runs
`share_room_history(..).await?` first and sends the invite request only
after it returns
([room/mod.rs L2140–2148](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L2140)
*[source]*). Two consequences follow:

- A share that fails with an error aborts the invite: no invite is sent.
  Whether kyubi then offers only a retry, or also an invite without
  history, is [Q70](open-questions.md#for-the-user). The switch
  `with_enable_share_history_on_invite` is a builder setting, kept in a
  `pub(crate)` field of the `Client` with no setter, so it is fixed for
  the `Client`'s lifetime *[source]* (client/mod.rs L420, builder/mod.rs
  L580). An invite without history would have to send the invite request
  some other way.
- The to-device message (step 6, `send_to_device` at
  [shared_room_history.rs L127](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/shared_room_history.rs#L127)
  *[source]*) is sent before the invite. If the invite request then
  fails, B's devices have received a bundle from A with no invite in the
  room's state.

An invite from A to B is a public act. It joins the two user IDs in the
room's state for every member and every participating server to see.
When A invites another local account, kyubi says this in the invite
dialog. The to-device bundle message is visible as metadata to both
homeservers, as are the key query and one-time-key claim for B's devices
that precede it. When the invite succeeds, they add nothing to what the
invite already shows. When the invite fails after the share, these
requests are the only link, and only the two homeservers see it.

**Egress review ([D16][dr]).** Step 6's key query and one-time-key claim
for B, the bundle upload (step 5) and the to-device message are egress
paths that link two local accounts. They must be listed in the
[egress inventory](privacy-and-security.md#egress-inventory), with what
each homeserver learns, and must pass the
[egress review](privacy-and-security.md#third-party-egress-review).
Whether they may leave, and by which route, is `kyubi-core`'s egress
decision under the sending account's network policy. All four go to A's
own homeserver, which reaches B's homeserver over federation for the key
query, the claim and the to-device message *[inferred]*.

### Route 2: in-process export and import

**Status: proposed ([D12][dr]).** For rooms both accounts already share,
the only route the public SDK API allows is the file-based export and
import on `Encryption` *[source]*
([encryption/mod.rs L1866, L1927](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L1866)):

```rust
pub async fn export_room_keys(
    &self,
    path: PathBuf,
    passphrase: &str,
    predicate: impl FnMut(&InboundGroupSession) -> bool,
) -> Result<()>;

pub async fn import_room_keys(
    &self,
    path: PathBuf,
    passphrase: &str,
) -> Result<RoomKeyImportResult, RoomKeyImportError>;
```

Mechanics, as read in source:

- Export runs the predicate over every inbound group session in A's
  store. It encrypts the result in the spec's key-export format, with
  500,000 PBKDF2 rounds, on a blocking thread, and writes it with
  `File::create(path)`. The file gets the process's default permissions,
  so kyubi restricts the directory it is created in
  ([Executing a share](#executing-a-share)).
- Import decrypts the file and calls the store's
  `import_exported_room_keys`, which keeps the better copy when B
  already has the session. Then it calls
  `self.backups().maybe_trigger_backup()`.
- The import takes no filter. **The export predicate is the only point
  where the set of moved sessions is chosen.**
- `RoomKeyImportResult` has `imported_count`, `total_count` and `keys`,
  a map from room ID to sender key to a set of session IDs
  ([matrix-sdk-crypto lib.rs L67](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/lib.rs#L67)).
- An imported session gets `imported: true`, `backed_up: false`, its
  exported `shared_history` flag, and `SenderData::default()`, which is
  `SenderData::legacy()` (`UnknownDevice { legacy_session: true, .. }`)
  ([inbound.rs L816–855](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/olm/group_sessions/inbound.rs#L816)).
- `Device::is_owner_of_session` returns `false` for every imported
  session
  ([device.rs L187–212](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/identities/device.rs#L187)).
  Its authenticity can therefore never be upgraded later.
- After the import, the crypto store notifies
  `room_keys_received_stream`. The SDK's own test
  `test_import_room_keys_notifies_stream` asserts this. The event
  cache's redecryptor listens to that stream and re-decrypts events it
  holds that failed to decrypt
  ([redecryptor.rs module docs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/event_cache/redecryptor.rs#L15)).
  That open timelines update without a reload is inferred from this
  chain and needs an integration test
  ([Q34](open-questions.md#settled-by-a-test-or-prototype)).

The in-memory functions (`OlmMachine::store().export_room_keys` and
`import_exported_room_keys`) are not reachable, because
`Client::olm_machine()` is `pub(crate)`. A store-to-store API without
the temporary file is [Q15](open-questions.md#waiting-on-upstream).

### Route 3: m.forwarded_room_key across users (not viable)

The SDK's key gossiping refuses this in both directions
([research/matrix-sdk.md §10](research/matrix-sdk.md)).
`should_share_key` answers another user only for a session originally
shared with that exact device. `should_accept_forward` accepts forwards
only from the user's own verified devices. It would also send to-device
traffic from A to B through both homeservers, which links the accounts
([research/tor-privacy.md §2.5](research/tor-privacy.md)). kyubi does
not use it and does not ask for it upstream. Any later path that sends
to-device traffic from one local account to another would be a new
egress path under [D16][dr]: it must be listed in the
[egress inventory](privacy-and-security.md#egress-inventory) and pass
the [egress review](privacy-and-security.md#third-party-egress-review)
before it is merged.

### The same user ID logged in twice

When two local accounts have the same user ID, they are two devices of
one user. Standard own-device mechanisms apply: verification between own
devices, `automatic-room-key-forwarding` (a default matrix-sdk feature)
and the shared key backup. Route 2 is unnecessary. The key-share policy
refuses such a pair with the reason `SameUser`, and the opt-in UI points
to own-device verification instead.

### The key-share policy

**Status: proposed ([D12][dr]; the extensions are marked).** The policy
is a pure function in `kyubi-core::key_share`. It is verified with Verus
([verification.md](verification.md)). Its answer is either a **permit**
or a set of refusal reasons. Nothing else in kyubi can produce a permit.

#### Inputs

`kyubi-matrix` gathers the facts from both accounts' local state. It
passes them as plain data: no matrix-sdk types, no I/O. The policy runs
in two stages, because the public SDK API cannot list A's inbound
sessions. The export predicate is the only public code that visits them
(`Client::olm_machine()` is `pub(crate)`, and no other public
`Encryption` method enumerates inbound sessions *[source]*).

- **Stage 1, the pair decision**, runs before the export, on the pair
  and room facts.
- **Stage 2, admission**, runs inside the export predicate, once for
  each session in A's store.

| Fact | Stage | Source | Basis |
|---|---|---|---|
| `source`, `target`: `acct-id`s | 1 | the request | [D12][dr] |
| Both accounts registered, signed in and unlocked | 1 | actor states | [D12][dr] ("accounts logged in on this client") |
| Target accepts imported keys: its `encryption.receive_from` is not `cross-signed` | 1 | the target's resolved setting | [Strict trust](#strict-trust-q10) |
| Source user ID ≠ target user ID | 1 | sessions | [Same user ID](#the-same-user-id-logged-in-twice) |
| Room ID | 1 | the request | [D12][dr] |
| Source membership and target membership | 1 | each account's room state | [D12][dr]: both must be `Joined` |
| Current history visibility | 1 | source's room state | **extension**: refuse when `joined` or `invited`, as the SDK's MSC4268 path does |
| Key sharing allowed at all | 1 | the resolved `key_share.allowed` (application scope, `tighten-only`, so a policy can forbid it) | [D12][dr]; [configuration.md](configuration.md) |
| Opt-in for (source → target) at this room, or at a space containing it | 1 | the resolved `key_share.share_with` setting of the source's context | [D12][dr] |
| Network policies of both accounts | 1 | registry | **extension** ([Tor accounts](#tor-accounts)) |
| Linkability acknowledgement for the pair | 1 | whether the source's resolved `key_share.link_acknowledged` contains the target | **extension** |
| Target backup enabled | 1 | target's backup state | **extension** ([Key backup](#key-backup-of-shared-keys-q9)) |
| Withheld codes the target holds, by session ID | 1 | the target's undecryptable events in that room: `UnableToDecryptReason::MissingMegolmSession { withheld_code }` | **extension**: honour the sender's refusal |
| Each session's room ID, session ID and `shared_history` | 2 | the `InboundGroupSession` the predicate is called with | [D12][dr] |

The withheld facts are best effort. kyubi knows a withheld code only for
sessions whose events B already holds as undecryptable. A session B has
never seen an event for carries no code, and stage 2 then relies on
`shared_history` alone.

The opt-in is **directional** as proposed: sharing A's keys into B does
not share B's keys into A. Whether it should be directional or symmetric
is part of [Q21](open-questions.md#for-the-user). It is stored in the
*source* account's settings, at space or room scope, as a list of target
`acct-id`s:

```jsonc
// <config>/accounts/acct-…A/settings.jsonc (planned shape; names are proposed)
{
  "spaces": {
    "!spaceid": { "key_share.share_with": ["acct-…B"] }  // rooms pinned to the space
  },
  "rooms": {
    "!roomid": { "key_share.share_with": [] }             // except this one
  }
}
```

[D12][dr] scopes the opt-in to an account pair and a room or space. So
`key_share.share_with` has max scope `room` and merge kind `replace`,
and a non-empty value at account, profile or application scope is
ignored with a diagnostic. Its safety order is `subset`: fewer targets
is safer. A space layer whose binding to the room is not pinned is an
untrusted layer, so its list is met with the default `[]` and grants
nothing ([configuration.md](configuration.md#layer-trust)). A space
admin who attaches a room to the space therefore cannot extend a share
to it. A space-level opt-in covers only the rooms the user pinned to
that space, and whether that is the right rule is part of
[Q21](open-questions.md#for-the-user). A room's own value replaces its
space's. A `policy` scope may lock the setting to `[]`, or lock
`key_share.allowed` to `false`.

#### Decisions

**Stage 1** grants a permit only when every rule below holds. Otherwise
it returns every reason that failed, so the UI can explain the refusal.

1. `source ≠ target`, both are registered and usable, and the target's
   `encryption.receive_from` is not `cross-signed`.
2. The user IDs differ.
3. Both memberships are `Joined`.
4. `key_share.allowed` is `true`, and the resolved opt-in for (source,
   room) names the target.
5. The current history visibility is `shared` or `world_readable`
   (extension).
6. If either account's network policy is `tor` or `tor-external`, or the
   target's backup is enabled, the pair's link acknowledgement is set:
   the source account's `key_share.link_acknowledged` contains the
   target (extension). The exact Tor rule is part of
   [Q21](open-questions.md#for-the-user).

**Stage 2** admits a session only if all three of these hold:

7. its room ID is the permit's room;
8. its `shared_history` flag is `true`;
9. the target holds no withheld code for it that records the sender's
   refusal (extension). The blocking codes are `m.blacklisted`,
   `m.unverified`, `m.unauthorised`, `m.history_not_shared` and any
   unknown code. `m.no_olm` and `m.unavailable` record delivery
   failures, not refusals, and do not block. The codes are the variants
   of `WithheldCode` in matrix-sdk-common
   ([deserialized_responses.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-common/src/deserialized_responses.rs)
   *[source]*).

If the export admits no session, nothing is imported and the result is
reported as `NothingToShare`.

#### The permit: a capability token

```rust
// kyubi-core::key_share (planned). Plain Rust shown; the Verus specs live with it.
pub struct KeySharePermit {
    source: AcctId,
    target: AcctId,
    room: RoomIdBuf,
    withheld: WithheldBySession,    // stage-1 fact used by stage 2
    admitted: SortedSessionIds,     // grows only through admit()
    membership: MembershipSnapshot, // what the decision assumed
}

pub enum KeyShareDecision {
    Permit(KeySharePermit),
    Refuse(RefusalSet),
}

/// Reread just before the import: both memberships and the resolved
/// facts that rules 4 and 6 read, for the permit's source, target and room.
pub struct RecheckFacts {
    membership: MembershipSnapshot,
    allowed: bool,                    // key_share.allowed
    share_with: Vec<AcctId>,          // key_share.share_with for (source, room)
    source_network: NetworkKind,
    target_network: NetworkKind,
    link_acknowledged: bool,          // the target is in the source's key_share.link_acknowledged
    target_backup_enabled: bool,
}

/// Stage 1: rules 1–6.
pub fn decide(facts: &KeySharePairFacts) -> KeyShareDecision;

impl KeySharePermit {
    /// Stage 2: rules 7–9. Returns true and records the session iff they hold.
    pub fn admit(&mut self, session: &SessionFact) -> bool;
    pub fn admitted(&self) -> &SortedSessionIds;
    pub fn source(&self) -> &AcctId;
    pub fn target(&self) -> &AcctId;
    pub fn membership(&self) -> &MembershipSnapshot;
    /// Before the import: true iff `now.membership` equals the snapshot the
    /// decision assumed and rules 4 and 6 hold for `now`.
    pub fn still_holds(&self, now: &RecheckFacts) -> bool;
    /// After the import: Ok iff every imported (room, session) is the permit's
    /// room and in `admitted()`.
    pub fn post_check(&self, imported: &ImportedKeys) -> Result<(), Mismatch>;
}
```

The export predicate is a thin adapter:
`|s| permit.admit(&SessionFact::from_sdk(s))`. `export_room_keys` takes
an `FnMut` predicate, so the permit can record admissions while the
export runs. A single export does both the choosing and the writing. The
SDK still visits every inbound session in A's store on each export, and
every export pays the 500,000-round KDF. The batching under
[When shares run](#when-shares-run) keeps the number of exports low.

The shell cannot get around the check, for these reasons:

- **Private fields, no constructor.** The fields are private to
  `kyubi-core`. The type has no public constructor, `Default`,
  `Deserialize` or `From`. `decide` is the only function that returns
  one, and `admit` is the only way to add a session to it.

- **Not `Clone` or `Copy`.** The executor takes the permit by value and
  consumes it, so one decision authorises one export and one import.

- **Bound.** A permit names its source, target and room. After the
  export it also names the exact session IDs the export wrote.

- **Rechecked at execution.** Facts can go stale between the decision
  and its use. Before the import the executor reads both memberships
  again and rereads from the resolver the settings rules 4 and 6 depend
  on: `key_share.allowed`, `key_share.share_with` for (source, room) and
  `key_share.link_acknowledged`, with both network policies and the
  target's backup state. It aborts unless `permit.still_holds(&now)` is
  true. An opt-in turned off, `key_share.allowed` locked to `false`, or
  a link acknowledgement withdrawn between the decision and the import
  therefore stops the share. The comparison is in `kyubi-core`
  ([D15][dr]); the executor only gathers `RecheckFacts`. A change made
  while the import itself runs is not caught, because the import is one
  SDK call, and keys already imported cannot be taken back
  ([Revocation](#revocation)).

- **Lint-enforced.** `Encryption::export_room_keys` and
  `Encryption::import_room_keys` are listed in Clippy's
  `disallowed-methods` everywhere in the workspace. The one exception is
  `kyubi-matrix/src/key_share.rs`. It has four call sites:
  - the permit-driven export;
  - the permit-driven import;
  - the user's own "export room keys to a file" and "import room keys
    from a file" actions, for one account at a time. These take no
    permit. Each is gated by a separate confirmation type that holds a
    user-chosen path and a single `acct-id`, so it cannot move keys
    between two local accounts in one step.

  This is the same mechanism that confines `reqwest::Client`
  construction to `kyubi-net`
  ([architecture.md](architecture.md#shape-of-the-system), boundary 3).

- **Post-checked.** After the import, the executor converts
  `RoomKeyImportResult::keys` into plain `ImportedKeys` and calls
  `permit.post_check`, which confirms that every session ID in it is in
  `permit.admitted()` and that every room in it is the permit's room. A
  mismatch cannot happen while the predicate is correct. If it does, the
  executor logs an error, writes no ledger entries and disables key
  sharing for the pair until the user re-enables it.

#### What Verus proves and what it does not

The proofs are **verified** in the glossary's sense:

- `decide` returns `Permit(p)` only if rules 1–6 hold for its input. A
  new permit has no admitted sessions.
- `admit` returns `true` exactly when rules 7–9 hold for its argument.
  Every session in `p.admitted()` was admitted by such a call, and no
  call removes one.
- `decide` is total, and on refusal its reason set is non-empty.
- `still_holds` returns `true` exactly when its argument's memberships
  equal `p.membership()` and rules 4 and 6 hold for its resolved
  settings, networks and backup state (property KS-14 in
  [verification.md](verification.md#3-key-share-policy)).
- `post_check` returns `Ok` exactly when every imported (room, session)
  pair has the permit's room and a session ID in `p.admitted()`.

Fact gathering in `kyubi-matrix`, the conversions
`SessionFact::from_sdk` and `ImportedKeys` from `RoomKeyImportResult`,
and the file handling are **tested**, not verified: integration tests
against a mock homeserver with two `Client`s
([Q74](open-questions.md#settled-by-a-test-or-prototype) for its
plain-HTTP loopback URL). They are boundary conversion and I/O, which
[D15][dr] leaves to the shell. The proof covers the decisions, given the
facts. It cannot prove that the facts describe the world.

### Executing a share

**Status: proposed.** The permit moves through the account actors in a
fixed order, so no actor ever touches another account's `Client`.

```mermaid
sequenceDiagram
    participant UI as kyubi-ui
    participant KS as key-share coordinator<br/>(kyubi-matrix)
    participant Core as kyubi-core::key_share
    participant A as actor A (source)
    participant B as actor B (target)
    UI->>KS: share(A to B, room R)
    KS->>A: gather facts (membership, visibility)
    KS->>B: gather facts (membership, withheld codes, backup)
    KS->>Core: decide(pair facts)
    Core-->>KS: Permit(p) or Refuse(reasons)
    KS->>A: export(p): predicate = p.admit, temp file, random passphrase
    A-->>KS: p (admitted sessions), file
    KS->>B: import(p, file): recheck memberships and opt-in, import, post-check
    B-->>KS: RoomKeyImportResult
    KS->>KS: delete file, zeroize passphrase, write ledger
    KS-->>UI: report (n sessions shared)
```

- **Temporary file.** The file is created in
  `<data>/accounts/<target>/keyshare/tmp/` with a random name. kyubi
  sets owner-only permissions on that directory, and ACLs on Windows,
  where arti's `fs-mistrust` does nothing
  ([research/tor-privacy.md §2.7](research/tor-privacy.md)). The
  passphrase is 32 random bytes, base64-encoded, held in `Zeroizing`
  memory, and never written anywhere. A deleted file's remains are
  useless once the passphrase is gone. At startup kyubi deletes any
  leftover files in `keyshare/tmp/`.
- **Ledger.** `<data>/accounts/<target>/keyshare/ledger` records, for
  each imported session, the room ID, session ID, source `acct-id` and
  time. It is encrypted with a key derived from the target's store key
  ([D14][dr]). It is not a cache: the provenance badge depends on it,
  and the SDK keeps no such record for file imports. It is also a local
  record that links the two accounts. Removing the target deletes its
  ledger with its data directory. Removing the source leaves the
  target's entries in place, naming an `acct-id` that no longer exists,
  and their badges then read "your removed account"
  ([Removing an account](#removing-an-account)).
- **No backup download on A.** Unlike the MSC4268 path, the executor
  does not call `download_room_keys_for_room` on the source. A network
  request on A followed by an upload on B is a correlated pair
  ([Timing linkage](#timing-linkage-d11)). A key that A holds only in
  its backup is shared once A has downloaded it for its own use.

### When shares run

**Status: proposed.**

1. **On opt-in.** Turning sharing on for (A → B, room or space) runs one
   bulk share per room after a random delay.
2. **On decryption failure.** When B's timeline shows an event it cannot
   decrypt (`MissingMegolmSession`) in a room where A → B is opted in,
   the coordinator collects such sessions over a random window (5–60 s)
   and runs one share for the batch.
3. **On demand.** The action `key_share::ShareNow` in a panel's context.

Whether an event triggers a share, and the length of each delay and
window, are `kyubi-core` decisions; the window is computed from a seed
the coordinator supplies ([D15][dr]). The coordinator only waits and
then asks `decide` for a permit.

New sessions created after both accounts joined normally reach B
directly through `m.room_key`. Trigger 2 covers the gaps: sessions sent
before B's device existed, or sent while B's device was excluded for a
reason other than an explicit withheld code.

### Trust and provenance display

**Status: proposed ([D12][dr] requires the marking).**

- **The SDK shield stays.** A session from a file import is permanently
  `AuthenticityNotGuaranteed`: grey in lax mode, red in strict mode
  ([Shields](#shields),
  [research/matrix-sdk.md §10](research/matrix-sdk.md)). kyubi shows it
  unchanged. The import cannot prove which device created the session,
  and hiding that would misstate what B knows.
- **kyubi's badge.** For an event whose `EncryptionInfo::session_id()`
  is in B's ledger, the timeline shows a badge: "Decrypted with keys
  from your account ‹label›", with the source account's marker. If the
  source account has been removed, the badge reads "your removed
  account". The badge explains the shield and does not replace it.
- **MSC4268 sessions.** When `EncryptionInfo::forwarder` is a local
  account's user ID, the badge reads "Keys shared on invite by your
  account ‹label›". Otherwise it shows the forwarder's user ID, as the
  SDK intends.
- The event's details view lists the session ID, how B obtained the key
  (direct, backup, invite bundle, key share) and, for key shares, the
  ledger time.

### History visibility and shared_history

The spec defines `shared_history` as the session creator's statement
that the session may be shared with future members. A client sets it
when the room's history visibility is `shared` or `world_readable` at
the time it sends the key. Recipients should record it
([spec v1.19, "Shareable encryption sessions"](https://spec.matrix.org/v1.19/client-server-api/)).
A session counts as shareable if it came from a key export whose entry
has `shared_history: true`.

kyubi honours this in three places:

- **Rule 8** admits only `shared_history` sessions. A copy therefore
  never gives B what the sender meant for joined members only.
- **Rule 5** refuses when the room is currently `joined` or `invited`,
  even for sessions flagged `shared_history` under an earlier setting.
  This matches the SDK's MSC4268 path and the spec's permission to share
  nothing in that case.
- **History visibility still applies to events.** The key share moves
  keys, not events. B decrypts only what B's homeserver lets B fetch.

### Linkability and blast radius

The table shows who could link the two accounts, and how, for each
mechanism. The entries marked *[inferred]* are reasoning from the
protocol, not observations.

| Mechanism | Who could link A and B | Record left behind |
|---|---|---|
| Route 1, MSC4268 invite | Every member and server in the room sees the invite. Both homeservers see a to-device message from A to B's devices, and A's homeserver stores the encrypted bundle. If the invite fails after the share, only the two homeservers see the link. | Invite in room state; the bundle file on A's media repository |
| Route 2, in-process copy | Nothing at the time of the copy. *[inferred]* Later, B decrypts history without any visible key delivery. If B backs up the imported sessions, B's backup holds the same room ID and session IDs as A's backup. Those IDs are in clear (below). | B's backup; the local ledger |
| Cross-verification, manual | A's homeserver receives A's key query for B and stores A's user-signing signature over B's master key. *[inferred]* If B is on another server, the query reaches B's homeserver over federation. | Signatures |
| Cross-verification, interactive | Both homeservers, through a DM room and its verification events. | DM room |
| Route 3 | Both homeservers, through to-device traffic. (Refused by the SDK anyway.) | — |

Every row that sends something to a homeserver is an egress path under
[D16][dr]. Route 1's key query, one-time-key claim, bundle upload and
to-device message, and the manual cross-verification's key query and
signature upload, must each have a row in the
[egress inventory](privacy-and-security.md#egress-inventory) that names
this linkage, and must pass the
[egress review](privacy-and-security.md#third-party-egress-review)
before the code that sends them is merged. Route 2 sends nothing at the
time of the copy. B's later backup upload is B's ordinary key-backup
path, whose inventory row should name the linkage in
[Q9](#key-backup-of-shared-keys-q9).

Session IDs are not secret. `m.room.encrypted` events carry `session_id`
in clear, so every server in the room sees them. Key backup stores keys
by room ID and session ID, alongside the clear fields
`first_message_index`, `forwarded_count` and `is_verified`. Only
`session_data` is encrypted
([spec v1.19, server-side key backups](https://spec.matrix.org/v1.19/client-server-api/)).
B's backup of an imported session therefore tells B's homeserver that B
holds a key for an event sent before B could have received it through
any visible channel. *[inferred]* An operator who also sees A's backup,
because both accounts are on one server or the operators collude, can
match the two.

**Blast radius.** Each copy widens the exposure of A's history in that
room:

- compromise of B's local store exposes it;
- so does compromise of B's backup together with B's recovery key;
- handing B's account to someone else hands it over too.

Removing the opt-in later does not take the keys back
([Revocation](#revocation)). The opt-in dialog states each of these
points in plain words before the first share.

### Tor accounts

**Status: proposed ([D6][dr], [D12][dr], and
[research/tor-privacy.md §2.5, §7](research/tor-privacy.md)).** When
either account in a pair uses `tor` or `tor-external`, the user probably
wants the two accounts unlinkable, and the copy works against that.

- The default stays off, like every pair
  ([research/tor-privacy.md §7](research/tor-privacy.md)).
- Opting in for such a pair takes a second confirmation, which adds the
  target's `acct-id` to the source account's
  `key_share.link_acknowledged` (rule 6). The confirmation names the
  backup linkage when the target backs up keys. Whether this is the
  right Tor rule is part of [Q21](open-questions.md#for-the-user).
- Route 1 is not suppressed for Tor accounts. Inviting one's own account
  is already the public link, and the invite dialog says so.
- Cross-verification stays off for any pair that includes a Tor account
  unless the user turns it on for that pair
  ([below](#cross-verifying-own-accounts-optional-off)).

### Key backup of shared keys (Q9)

The first half of [Q9](open-questions.md#settled-by-a-test-or-prototype)
is answered from source (2026-11-28, untested): imported sessions are
uploaded to the target's backup whenever the target has backups enabled.

- `import_room_keys` on `Client` passes no backup version. The store's
  import therefore does not mark sessions as backed up, since only a
  `from_backup_version` does that
  ([crypto store/mod.rs L1581–1598](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/store/mod.rs#L1581)).
  The import then calls `maybe_trigger_backup()`, which triggers the
  upload task when one exists
  ([encryption/mod.rs, body of `import_room_keys`](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L1927);
  [backups/mod.rs, `maybe_trigger_backup`](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/backups/mod.rs)).
- So when B has backups enabled, every shared session is uploaded to B's
  backup shortly after the import.
- The public API offers no way to import without that upload. The
  store-level `import_room_keys(.., from_backup_version, ..)` that could
  mark sessions as backed up sits behind the `pub(crate)` `OlmMachine`.
  Suppressing the upload, and confirming it against a server, are the
  open half of Q9. An upstream API of the kind
  [Q15](open-questions.md#waiting-on-upstream) asks for would also
  remove the upload.

**Consequence.** B's homeserver learns the room ID and session ID of
every shared session, in clear, together with the fact that B holds keys
for events sent before B could have received them through any visible
channel. A's backup holds the same session IDs. An operator who sees
both backups, because the accounts share a server or the operators
collude, can link A and B
([Linkability](#linkability-and-blast-radius)).

**Design response.** kyubi treats the upload as given:

- Rule 6 requires the link acknowledgement whenever the target backs up.
- The opt-in dialog names the backup linkage and offers to turn off B's
  backup. That affects all of B's keys, so the dialog says so.
- An integration test confirms the upload against a mock homeserver
  ([Q74](open-questions.md#settled-by-a-test-or-prototype)).
- If the suppression half is answered, the executor imports without the
  upload and rule 6 drops the backup condition. The Tor condition stays.

### Strict trust (Q10)

Under `CrossSignedOrLegacy`, `check_sender_trust_requirement` accepts a
session whose sender data is `UnknownDevice { legacy_session: true }`
([machine/mod.rs L2326–2385](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/machine/mod.rs#L2326)
*[source]*). File-imported sessions start with exactly that value.
Whether sender-data recalculation later changes it, and so stops the
event decrypting, is
[Q10](open-questions.md#settled-by-a-test-or-prototype), to be settled
by an integration test. Under `CrossSigned`, imported sessions are
refused, so `encryption.receive_from: cross-signed` and key sharing
exclude each other. Rule 1 refuses a share into such a target, and the
opt-in dialog shows that refusal instead of offering the share.

### Revocation

matrix-sdk 0.20's public API has no call that deletes an inbound group
session. Neither `encryption/mod.rs` nor the crypto store's public
functions offer one. Turning the opt-in off stops future shares only.
Keys already in B's store, and in B's backup, stay there until B's
account is removed or its backup is deleted. The opt-in dialog and the
settings description both say that a share cannot be undone. An upstream
API to forget imported sessions is
[Q61](open-questions.md#waiting-on-upstream).

## Cross-verifying own accounts (optional, off)

**Status: proposed, default off.** Mirage made accounts in the same
client verify each other automatically
([research/prior-art.md, own-account key sharing](research/prior-art.md)).
kyubi offers this per account pair, off by default, because it creates
records that link the accounts on their homeservers.

**What it gives.** Once A has verified B, A's view of B's messages is
"verified identity", with no `UnverifiedIdentity` shield. If B's
identity is later reset without the user's knowledge, A shows
`VerificationViolation`, which is a useful alarm for an account the user
controls. It does not change the `AuthenticityNotGuaranteed` shield on
key-shared sessions.

**Mechanism.** Both clients run in one process, so kyubi can compare
keys directly and needs no interactive SAS and no DM room.

1. A's client fetches B's identity from A's homeserver with
   `encryption().request_user_identity(B)`, which sends a `/keys/query`
   ([encryption/mod.rs L1488](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L1488)
   *[source]*).
2. kyubi compares that identity's `master_key()` with the master key
   that B's own client holds for itself. Only if they are equal does it
   continue. The comparison is a `kyubi-core` decision over the two
   keys' bytes and the pair's `accounts.cross_verify` entry, and it
   returns the permission to sign ([D15][dr]).
3. `UserIdentity::verify()` signs B's master key with A's user-signing
   key and uploads the signature. It needs A's user-signing private key,
   and it does not notify B
   ([users.rs L300–360](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/identities/users.rs#L300)
   *[source]*).
4. To make the verification mutual, kyubi repeats the steps from B's
   side, after an independent random delay ([D11][dr]).

**Linkage.** The spec says that the user-signing key, and the signatures
it makes, are visible only to the user who created them
([spec v1.19, cross-signing](https://spec.matrix.org/v1.19/client-server-api/#cross-signing)).
Other users cannot see the link. **A's homeserver can**: it stores the
signature over B's key, and it handled the key query. The mutual
direction tells B's homeserver the same about A. When B is on another
server, A's key query probably reaches B's homeserver over federation
*[inferred]*. Interactive verification (`request_verification`) is
worse, because it creates a DM room between A and B that both
homeservers see. kyubi never uses it between its own accounts.

**Egress review ([D16][dr]).** The mechanism above sends no to-device
message between A and B, since step 3 does not notify B *[inferred]*
from that source reading. It still sends two requests that link the
accounts on their homeservers, in each direction: the key query for the
other account and the signature upload. Before cross-verification is
built, both must be listed in the
[egress inventory](privacy-and-security.md#egress-inventory) with what
each homeserver learns, and must pass the
[egress review](privacy-and-security.md#third-party-egress-review).
Whether each request may leave, and by which route, is `kyubi-core`'s
egress decision under that account's network policy. The default-off
setting below matches the review's off-by-default rule.

Settings: `accounts.cross_verify` is a list of `acct-id` pairs, at
application scope, default empty. Pairs that include a Tor account need
the same second confirmation as key sharing.

## Timing linkage (D11)

**Status: proposed ([D11][dr]).** Accounts that act together can be
linked by colluding homeservers, even when Tor keeps their circuits
apart ([research/tor-privacy.md §2.5](research/tor-privacy.md)). The
mitigations in this document:

| Activity | Mitigation |
|---|---|
| Application start | Each account's actor starts after an independent random delay of 0 to `privacy.timing.startup_delay_max_secs` seconds (default 30), in random order. |
| Receipts, typing | Sent only from the focused panel's account. Reading a shared room in one context never marks it read in another. |
| Explicit multi-account actions ("leave with all my accounts", mutual cross-verification) | Run one account at a time, separated by independent random delays. Never in the same instant. |
| Key shares | Bulk shares start after a random delay. Shares triggered by decryption failures are batched over a random 5–60 s window. No backup download on the source. B's backup upload follows the import, which is separated from the triggering event by that window. |
| Dehydrated-device rotation | A weekly timer per account, with a random per-account offset. |
| Sign out everywhere, remove account | One account per action. Never fanned out. |
| Pausing and resuming | Resuming several accounts at once staggers them with random start delays. |
| Reconnecting after a network outage | Open: `SyncService`'s offline mode brings every account back within about a second, so kyubi may restart each actor after its own random delay instead ([Q72](open-questions.md#settled-by-a-test-or-prototype)). |

Every delay, order and window in this table is computed by `kyubi-core`
from a random seed that the shell draws from the OS and passes in
([D15][dr]). The shell holds no timing logic beyond waiting for the
duration the core returns, so the bounds on each delay are stated and
proved in one place. The quality of the seed is the shell's, and is
tested, not verified.

Random delays do not remove the correlation. They spread the accounts'
actions over a window that many other users' traffic also falls in, so a
match is weaker evidence. Accounts on the same homeserver can still be
linked by their operator from content and membership. Timing measures
cannot fix that, and the account-add view says so when a second account
on the same server is added with a Tor policy.

## Settings introduced here

**Status: proposed.** These names are proposals, written in
[configuration.md](configuration.md)'s convention. configuration.md owns
the setting registry, the scopes, the merge kinds and the safety orders.
It also defines `key_share.allowed` (application scope, `tighten-only`,
default `false`), the master switch that rule 4 reads. The D11 start
delay is `privacy.timing.startup_delay_max_secs`, defined in
[privacy-and-security.md](privacy-and-security.md#defaults).

| Setting | Max scope | Merge kind | Default |
|---|---|---|---|
| `accounts.marker_color` | account | replace | `auto`: the palette colour at the account's position in the registry order, mod 8; or a palette name, which pins it ([Account markers](#account-markers)) |
| `accounts.marker_tag` | account | replace | empty: the marker shows the label |
| `accounts.store_profile` | application | replace | `low-memory` |
| `accounts.cross_verify` | application | replace | `[]` |
| `composer.confirm_send` | room | replace | `never` |
| `notifications.show_account` | account | replace | `true` |
| `notifications.from_own_accounts` | room | replace | `false` |
| `encryption.send_to` | account | tighten-only | `cross-signed-devices` |
| `encryption.receive_from` | account | tighten-only | `cross-signed-or-legacy` |
| `encryption.strict_shields` | account | tighten-only | `false` |
| `encryption.dehydrated_device` | account | replace | `false` |
| `key_share.share_with` | room (non-empty only at space or room scope; safety order `subset`) | replace | `[]` |
| `key_share.link_acknowledged` | account (a set of target `acct-id`s in the source account's file; non-empty only at account scope; safety order `subset`) | replace | `[]` |

## Open questions

These questions in [open-questions.md](open-questions.md) bear on this
document:

- For the user:
  - [Q1](open-questions.md#for-the-user): what "sharing session keys"
    means.
  - [Q21](open-questions.md#for-the-user): the shape of a key-share
    opt-in: direction, the Tor rule, space bindings.
  - [Q70](open-questions.md#for-the-user): what kyubi offers when a
    failed MSC4268 share aborts an invite.
- Settled by a test or prototype:
  - [Q7](open-questions.md#settled-by-a-test-or-prototype): servers
    without simplified sliding sync.
  - [Q9](open-questions.md#settled-by-a-test-or-prototype): backup of
    imported keys. The upload half is answered from source above;
    confirmation and suppression are open.
  - [Q10](open-questions.md#settled-by-a-test-or-prototype): imported
    keys under `CrossSignedOrLegacy`.
  - [Q12](open-questions.md#settled-by-a-test-or-prototype): device
    names under OAuth, and whether a name the authorization server
    derived can be cleared.
  - [Q14](open-questions.md#settled-by-a-test-or-prototype): onion
    homeservers (partly answered 2026-12-02: login works; `.well-known`
    discovery open).
  - [Q33](open-questions.md#settled-by-a-test-or-prototype): memory and
    connections per account.
  - [Q34](open-questions.md#settled-by-a-test-or-prototype):
    re-decryption after a key import.
  - [Q36](open-questions.md#settled-by-a-test-or-prototype): OAuth
    through Tor Browser (answered from source 2026-12-01: paste the
    redirect URL back).
  - [Q37](open-questions.md#settled-by-a-test-or-prototype): sessions in
    Windows Credential Manager.
  - [Q71](open-questions.md#settled-by-a-test-or-prototype): restoring
    an account offline.
  - [Q72](open-questions.md#settled-by-a-test-or-prototype):
    `SyncService` offline mode versus staggered restarts.
  - [Q73](open-questions.md#settled-by-a-test-or-prototype): an
    authenticated-only media fetcher with per-account caches.
  - [Q74](open-questions.md#settled-by-a-test-or-prototype): loopback
    homeservers in tests (answered 2026-11-30: the harness allowlist).
- Waiting on upstream:
  - [Q15](open-questions.md#waiting-on-upstream): an in-memory export
    and import API.
  - [Q61](open-questions.md#waiting-on-upstream): forgetting imported
    sessions.

[dr]: architecture.md#decision-records
