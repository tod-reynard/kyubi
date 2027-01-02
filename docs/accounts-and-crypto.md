# Accounts and encryption

This document designs requirement **R4**: several Matrix accounts live
and usable at once in one window, not behind a switcher, sharing session
keys. It covers the account model and lifecycle, how several accounts
appear in one window, end-to-end encryption for each account, and the
sharing of room keys between the user's own accounts.

Status: **built in part**, checked 2026-12-18. Several accounts run live
in one window since milestone M3 (2026-12-01), and cross-signing,
verification, key backup, MSC4268 invites and the local key pool since
M5 (2026-12-02 and 2026-12-03);
[milestones.md](milestones.md#m5-encryption-complete) gives the
evidence. A crate, type, setting or file named here is not by that alone
built: what is left is in [TODO.md](../TODO.md). Status labels on each
part mean:

- **decided**: backed by an accepted decision record in
  [architecture.md](architecture.md#decision-records);
- **proposed**: the recommendation, or backed by a proposed record
  ([D11][dr], [D12][dr] and [D13][dr] are proposed; D12's local copy is
  superseded by the accepted [D46][dr]);
- **open**: waiting on a question in
  [open-questions.md](open-questions.md).

Crate names, glossary terms (local account, account actor, context,
panel, focus, key pool, safety order, untrusted layer, verified) and
decision IDs are used exactly as [architecture.md](architecture.md)
defines them. Setting keys follow [configuration.md](configuration.md)'s
convention: snake_case key segments and kebab-case enum values. Under
[D15][dr], every decision named here (the key-pool policy, the send-as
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
  - [One kyubi per data directory](#one-kyubi-per-data-directory)
- [Account lifecycle](#account-lifecycle)
  - [States](#states)
  - [Adding an account](#adding-an-account)
  - [Restoring at startup](#restoring-at-startup)
  - [Token refresh and server-side sign-out](#token-refresh-and-server-side-sign-out)
  - [Removing an account](#removing-an-account)
  - [Editing an account](#editing-an-account)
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
  - [Resetting the identity](#resetting-the-identity)
  - [Verification](#verification)
  - [When somebody's identity changes](#when-somebodys-identity-changes)
  - [Dehydrated devices](#dehydrated-devices)
  - [Excluding insecure devices (MSC4153)](#excluding-insecure-devices-msc4153)
  - [Shields](#shields)
- [Sharing room keys between own accounts](#sharing-room-keys-between-own-accounts)
  - [Why another account's key decrypts](#why-another-accounts-key-decrypts)
  - [Route 1: MSC4268 history sharing on invite](#route-1-msc4268-history-sharing-on-invite)
  - [The local key pool](#the-local-key-pool)
  - [Route 3: m.forwarded_room_key across users (not viable)](#route-3-mforwarded_room_key-across-users-not-viable)
  - [The same user ID logged in twice](#the-same-user-id-logged-in-twice)
  - [Sharing history with somebody already in the room](#sharing-history-with-somebody-already-in-the-room)
  - [History visibility and shared_history](#history-visibility-and-shared_history)
  - [Revocation](#revocation)
- [Cross-verifying own accounts (optional, off)](#cross-verifying-own-accounts-optional-off)
- [Timing linkage (D11)](#timing-linkage-d11)
- [Settings introduced here](#settings-introduced-here)
- [Open questions](#open-questions)

## Account model

A **local account** is one Matrix session on this machine: one user ID,
one device, one `matrix_sdk::Client`, identified locally by its
`acct-id`. Every account is live at the same time. Each is owned by its
own **account actor** on a tokio runtime of its own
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
change, such as its marker tag, is an account-scope setting in its
sealed `<data>/accounts/<acct-id>/settings.enc`
([configuration.md](configuration.md#sealed-account-settings)). Those
settings stay on the machine: settings sync, which would carry them in
account data under a kyubi namespace
([Q18](open-questions.md#for-the-user)), is off by default, and turning
it on says in the UI that the homeserver will learn the client's name
([D23][dr],
[configuration.md](configuration.md#optional-settings-sync-one-encrypted-blob)).
Nothing on disk is named with an MXID, room ID or homeserver name
([D23][dr]). The registry holds no client or device name either, because
kyubi sets none on the wire by default ([D23][dr]); a device name the
user typed lives on the homeserver and is read from it.

| Field | Meaning | Status |
|---|---|---|
| `label` | The account's neutral name, "Account N" with N the next free number. Accessible labels and the snapshot call the account by it, and the window does while the session's user ID is not known; otherwise the window draws the user ID ([D96](architecture.md#decision-records)). The user cannot set it ([privacy-and-security.md](privacy-and-security.md#at-rest), [Q22](open-questions.md#for-the-user)). | decided (spine, D96) |
| `homeserver` | The homeserver URL resolved at login. It names the server, so the registry is sealed at rest ([D32](architecture.md#decision-records)). | decided (spine) |
| `network.*` | The account's network policy (`network.policy`: `tor`, `tor-external`, `proxy` or `direct`, [D6][dr]) and its fields `network.tor.external_socks` (for `tor-external`) and `network.proxy.url` (for `proxy`). A `proxy` account always uses the URL the user entered, or the one of the VPN exit that was drawn for it ([D1390](architecture.md#decision-records)); then `network.exit` says which list the exit is from and what the list calls it. kyubi never takes a proxy from the OS or the environment ([D20][dr]): there is no field or setting for a system proxy, and `kyubi-net` gives every client either one explicit `Proxy::all` or `no_proxy()` ([privacy-and-security.md](privacy-and-security.md#network-policies)). These are registry fields, not settings. | decided (spine, [D6][dr], [D20][dr]); the field names are provisional |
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
`network` holds the policy as `direct`, `proxy` with `url` and, for a
VPN exit, `exit`, `tor`, or `tor-external` with `external_socks`.
`AcctId` (in `kyubi_matrix::storage`) displays as `acct-` and a
hyphenated v4 UUID. The module reads and writes the registry and decides
nothing: allocating labels and order, and what to do with an unreadable
file, are left to the caller.

*Written, 2026-12-01 (M3):* `kyubi_matrix::storage::AccountBook` opens
the state key and the registry at startup as the core's
`state_key_action` answers (ST-8). A registry whose key is gone is
renamed to `accounts.enc.set-aside-<n>` untouched and a fresh one is
started; a registry that does not open under its own key stops startup
instead of being replaced. In a run whose secrets go to the harness's
fixture store, a registry with no key in that store stops startup as
well, before anything in the root is created or moved: its key may be in
the OS keyring (ST-18, 2026-12-22). The same goes for a `keys.enc` that
opens and holds no state key ([D392](architecture.md#decision-records)).
Every password login records its account once the session is stored,
labelled "Account N" with N from `next_account_label` (ST-6), ordered by
`next_order` (ST-7), and in the profile of the window it was added from
(D37). One lock serializes the writes. `profile` was added without a
version bump: a registry written before it reads every account into
`default`. `kyubi` passes the registry's homeservers to the automation
gate as the root's stored accounts (AG-1). Accounts are not restored at
startup yet
([Restoring at startup](#restoring-at-startup)).

### What each account owns

**Status: decided ([D4][dr], [D6][dr], [D14][dr])** except where marked.

| Resource | Where | Notes |
|---|---|---|
| `matrix_sdk::Client` | account actor | Owns the `OlmMachine`, event cache and send queue. |
| State and crypto stores | `<data>/accounts/<acct-id>/sdk/` | `matrix-sdk-state.sqlite3`, `matrix-sdk-crypto.sqlite3`. Two accounts never share a directory ([research/matrix-sdk.md §2](research/matrix-sdk.md)). |
| Event-cache and media stores | `<cache>/accounts/<acct-id>/` | Placed there through the `cache_path` argument of `sqlite_store_with_config_and_cache_path`, which opens these two stores under the cache path with the same config and key *[source]* ([builder/mod.rs L333, L832–849](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/builder/mod.rs#L333)). |
| Message index | `<cache>/accounts/<acct-id>/messages.sqlite3` | kyubi's own, for the search, encrypted page by page under the same key as the stores ([D890, D891][dr]). Filled from the account's own event cache alone. |
| Store key | OS keyring, `acct-id`; `<data>/keys.enc` where no keyring exists | A random 32-byte key passed through `SqliteStoreConfig::key` ([D14][dr]). |
| Serialized session | OS keyring, `acct-id`; `<data>/accounts/<acct-id>/session.enc` when it does not fit the keyring | `Client::session()` serialized. Rewritten on every token refresh. Whether a session fits Windows Credential Manager's 2,560-byte limit is [Q37](open-questions.md#settled-by-a-test-or-prototype). |
| `reqwest::Client` | built by `kyubi-net::make_http_client(EgressPermit)` | One per account, so connection pools and TLS session caches are never shared. For Tor accounts it also has its own SOCKS credentials and so its own isolated arti client ([D6][dr], [research/tor-privacy.md §5](research/tor-privacy.md)). |
| `SyncService`, `RoomListService`, open `Timeline`s, `SpaceService`, `ThreadListService` | account actor | One of each per account ([D4][dr]). |
| kyubi's own encrypted caches | `<data>/accounts/<acct-id>/media/` | Keyed by (account, mxc). No GPUI image-cache entry is shared between accounts ([research/tor-privacy.md §5](research/tor-privacy.md)). How the media fetcher keys its caches and never falls back to unauthenticated media is [Q73](open-questions.md#settled-by-a-test-or-prototype). |
| Account-scope settings | `<data>/accounts/<acct-id>/settings.enc`, and `rooms.enc` beside it for its rooms and spaces | Sealed ([configuration.md](configuration.md#sealed-account-settings), [D620, D146][dr]). |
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
  The other headers and TLS stay as matrix-sdk's default feature set
  produces them ([D23][dr]), but for the key exchange, which is
  `network.connections.key_exchange`'s ([D720][dr]).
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
application-scope setting `advanced.storage.store_profile` (`low-memory` | `default`) lets a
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
is.

### One kyubi per data directory

kyubi runs one process per data directory. At startup, before it reads
the settings or asks for a key, it takes the operating system's lock on
`<data>/kyubi.lock` and holds it until its accounts have ended, so two
kyubi processes never sync the same account or write over each other's
account list ([D790](architecture.md#decision-records), built
2026-12-23: `kyubi_platform::hold_instance`). A start that finds the
lock held waits eight seconds for a kyubi that may be quitting, then
says that kyubi is already running and ends.

On Windows, `<data>` is `AppData\Local\kyubi\data`. A start that finds
the data of an earlier version under `AppData\Roaming` moves them there
first ([D792](architecture.md#decision-records)).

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
    WaitingForTor --> Starting: bridge ready
    Starting --> Syncing: sync runs
    Starting --> Unsupported: no MSC4186 (D13)
    Syncing --> WaitingForTor: bridge down
    Syncing --> Offline: network error
    Offline --> Syncing: retry
    Syncing --> Error: another error
    Error --> Syncing: sync runs again
    Syncing --> Stopped: sync ended, or the actor shut down
    Syncing --> Paused: user pauses
    Paused --> Starting: user resumes
    Syncing --> SoftLoggedOut: UnknownToken, soft_logout
    SoftLoggedOut --> Starting: re-authenticated, same device
    Syncing --> SignedOut: UnknownToken, hard
    SignedOut --> [*]: removed or logged in again as a new device
```

`Starting` includes the random start delay at application startup
([D11][dr]). A paused account sends nothing at all: no sync, no
receipts, no presence, no backup uploads.

`Error` and `Stopped` joined the diagram on 2026-12-05, from the account
actor, which had them of its own. An account is in `Error` when its sync
stopped on an error that is no network error while the server still
accepts its token, and in `Stopped` when its sync ended by itself or its
actor was shut down. The diagram draws the usual edges. Which state
follows a report of the sync service, a rejected token or the actor's
shutdown is decided for every state by `kyubi-core::account_state`
([D15][dr]; [verification.md §18](verification.md#18-account-state),
verified 2026-12-05): a sync report moves only an account that syncs or
sends, a rejected token signs out an account in any state, and a
signed-out account stays signed out through later sync reports and
through a stop. The account actor publishes the core's answers since
2026-12-05. The edges for unlocking and signing in again are not built;
the Tor bridge and an unsupported server are taken only by the restore
at application start (2026-12-07). The core decides them since
2026-12-07 (specified then, and proved the same day;
[verification.md §18](verification.md#18-account-state), AS-9 to AS-15),
with a start decision beside them: an entry that is not `enabled` starts
`Paused`, and one whose keys cannot be read starts `Locked`. Where the
diagram and that section differ, the section decides
([Q192](open-questions.md#for-the-user)). Since 2026-12-23 the diagram
shows that a ready bridge and a login after a soft sign-out lead to
`Starting`, and that a helper that exits sends a running `tor` account
back to `WaitingForTor` ([Restart](privacy-and-security.md#restart)). It
does not show that a pause is taken from every state but the signed-out
two.

Since 2026-12-07 a restored account starts where the core's `at_restore`
says, and its restore asks `after_bridge` and `after_server_check`
([Restoring at startup](#restoring-at-startup)). `Starting` builds the
`Client` from the `/versions` answer the account's store holds, so an
account restores and shows its stored rooms without the network
([Q71](open-questions.md#settled-by-a-test-or-prototype), [D73][dr],
proposed). `SyncService`'s offline mode, which brings every account back
within about a second and so defeats [D11][dr]'s independent delays, is
not used ([Q72](open-questions.md#settled-by-a-test-or-prototype)). A
restore that fails for another reason than an unsupported server ends
`Stopped` ([Q227](open-questions.md#for-the-user)).

*Built, 2026-12-18 ([D107][dr], proposed; bug B2):* an account whose
sync stopped on an error starts it again. matrix-sdk-ui's `SyncService`
ends its loop on any error and leaves the start to its caller; the
actor's command loop asks the core
([verification.md §45](verification.md#45-sync-restarts), SY-1 to SY-10)
at each report of the service, and a failure arms one restart after a
delay drawn from the account's own seed, in a window that doubles from
1–2 s to 30–60 s with each failure since the room list last ran
([Q364](open-questions.md#for-the-user) asks about the numbers and about
ever stopping). When the delay ends, the service starts again if the
account is `Syncing`, `Offline` or `Error`, and never when it is signed
out, paused, stopped, unsupported or waiting for its Tor bridge; the
same `SyncService` on the same `Client` starts, so no route changes
([D6][dr]). A failure whose cause is a failed transport (no HTTP answer:
reqwest could not send the request, its connection closed first, or it
timed out) shows as `Offline`, any other as `Error`, among them a
redirect the egress policy refused and a body that failed to read. A TLS
certificate that fails verification is a connection that could not be
made, so it too shows as `Offline`. The service's own `Running`, which
`start()` sets before any request, leaves `Offline` and `Error` as they
are; the first sync response brings the account to `Syncing` (AS-5,
AS-16), and with it the facts refresh (GT-13) and a poll's return. A
wake (`Command::Wake`) arms a restart within 0–5 s. Since 2026-12-19
([D111][dr], proposed) Windows sends one to every account on a resume
from sleep and on a network change, each account drawing its own delay
(D11); Linux and macOS report nothing yet, a wake leaves a long poll the
network took with it to its own error, and a failure reported after a
wake replaces its short delay ([TODO.md](../TODO.md), "The platform's
wake hooks beyond Windows"). Tested by `kyubi-matrix`'s `sync_restart`
module (the core's rules) and `kyubi-e2e`'s `outage` module: an
account's network is cut and restored at the harness relay, and it shows
`Offline` and syncs again in the same actor; a refused sync shows
`Error` and comes back; a wake, also one the platform reported, comes
back before its delay; a signed-out account sends no sync again; and
after a long outage the next one starts again from the shortest delay.

*Built 2026-12-26* ([D1110][dr]): what an account does by itself never
holds back what the user sends. Its loop waits for no answer to a read
receipt, a typing notice or a question about the server, and one second
at most for the first messages of a room or a thread. Tested by the
`outage` module too, with a server that answers 502 and one that says
nothing.

*Pausing, built 2026-12-25* ([D594, D595][dr]; the core's
`connect_when`,
[verification.md §146](verification.md#146-when-an-account-is-connected)).
`Manager::pause` writes that the account rests into the registry, ends
its actor and leaves its entry, its session and its stores as they are.
`Manager::connect` starts the same account again in its place, with the
policy, the proxy and the settings of its own that it has then. Its
panels stay open with what they show. A pause by hand is kept in the
registry as `enabled = false` and stands until the user connects the
account; `accounts.connection.start_mode` says what an account that was
not paused by hand does when its profile is connected, and an
`on-demand` account pauses by itself after
`accounts.connection.idle_pause_minutes` without use. What waits to be
sent holds the first press of a pause back, and any pause by itself. It
is counted from the store, since the SDK's send queue starts to send
when it is asked, and a message that was refused for good does not
count. If the registry can't be written, the account pauses all the
same; the status line and the account's page say that the next start
does not know of it, and pausing it again saves it.

### Adding an account

*Built, 2026-12-17, and with every policy and the browser since
2026-12-22 ([D310, D311](architecture.md#decision-records)):* the
account manager's form ([ui-and-keyboard.md](ui-and-keyboard.md#views))
adds an account under the policy chosen in it, by password or through
the browser. For a password it asks for the whole user ID,
`@name:example.org`, and the SDK discovers the homeserver from the
server name; an address is typed only for a server that its name does
not lead to. After the login the session's user ID is compared with the
one typed, without regard to ASCII case. If they differ, kyubi logs the
new session out and adds no account (`AddFailure::OtherUser`, or
`OtherUserSignedIn` when the server did not take the logout within 20
seconds, [D96](architecture.md#decision-records)). A login through the
browser needs only the server; a whole user ID typed beside it is
compared the same way. QR login and a chosen device name are not built
([TODO.md](../TODO.md), "What the login form still lacks").

**Stopping and undoing** (component 98,
[verification.md](verification.md#98-adding-an-account)). The user can
stop an add. Until the login is sent it ends at once; after that the
server's answer is waited for, since it may be a new device (AA-1). An
add that stopped or failed signs its device out and removes its registry
entry, stores, store key and session, unless the account may have
published its cross-signing identity: then it stays as an account
(AA-2). The form says whether a device is left on the server, or may be
(AA-3). The login request is sent once, without matrix-sdk's retries, so
that a refusal means that no device was made.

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
   *Built, 2026-12-13 (M6 task 9B):* `build_client` resolves what the
   user typed with `server_name_or_homeserver_url` on the onboarding
   stage. The core judges the host the SDK contacts first, then the host
   the `.well-known` answer names, before the client's first request to
   it, and a refusal drops the client; a login response's `well_known`
   never moves the homeserver. The registry's `homeserver` is the URL
   discovery resolved, as typed when it is the typed URL, and every
   later start builds for it with `homeserver_url`.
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
     name: a later rename cannot return it to none (tried again
     2026-12-26, [D545][dr]), and an empty name is stored and returned
     to key queries, which makes it distinctive
     ([privacy-and-security.md](privacy-and-security.md#user-agent-and-device-display-names)).
   - **OAuth 2.0** (MSC3861, spec v1.15):
     `client.oauth().login(redirect_uri, None, Some(registration_data), None)`,
     then `.build()`. kyubi opens the system browser on the URL and
     finishes with `finish_login(UrlOrQuery)`. The redirect URI is a
     loopback listener. `ClientMetadata` is the minimum the server
     accepts ([D23][dr]): no `client_name`, never a `logo_uri`, and a
     `policy_uri` or `tos_uri` only if a server requires one. The spec
     and MAS require a `client_uri`, so it stays; it is the residual
     fingerprint: a page on GitHub Pages that names kyubi. OAuth is
     therefore taken only where the server offers no single sign-on, and
     after the user agreed to be marked as a user of kyubi ([D311][dr],
     AA-11;
     [privacy-and-security.md](privacy-and-security.md#oauth-client-metadata)).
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
   - **Legacy SSO** (`m.login.sso`), the first choice for a login
     through the browser, because it registers nothing. The steps are
     kyubi's own (`account/login.rs`), not the SDK's `login_sso`, which
     opens the browser itself and hears one request only. It has the
     same browser caveat as OAuth. Like password login it sends no
     `initial_device_display_name` unless the user chose a name after
     the spec's warning ([D23][dr]).
4. **Persist.** The serialized session goes to the keyring (or to
   `session.enc`), then the registry entry is written, with the next
   free "Account N" as its label. If the process dies in between, the
   next start finds an orphan store directory with no registry entry and
   deletes it. *Not built:* the orphan check (TODO.md, "Removing an
   account"). An add that failed removes its store key and store
   directories itself since 2026-12-22 (AA-2).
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
   One exception precedes the drop (2026-12-02, M5). After a password
   login, kyubi waits for the encryption setup of step 7, which the SDK
   runs on the onboarding `Client` with the login's password, so its
   requests use the onboarding route, the throwaway slot under Tor
   ([Cross-signing bootstrap](#cross-signing-bootstrap); inventory row
   2). The owner has not reviewed this route change.
6. **Privacy defaults before the first sync**: presence offline, private
   receipts, no typing notices
   ([privacy-and-security.md](privacy-and-security.md)).
7. **Encryption setup**
   ([Encryption per account](#encryption-per-account)).
8. **Start the actor.** A newly added account starts at once. A random
   start delay applies when its profile is activated, and only where
   `privacy.timing.within_profile` is on for it ([D134][dr]).

Two registry entries may hold the same user ID only if the user logs in
twice on purpose. The add-account view warns when the user ID is already
present, or may be where an account's user ID cannot be read (AA-6,
built 2026-12-22)
([The same user ID logged in twice](#the-same-user-id-logged-in-twice)).
It looks at the accounts of the window's own profile only: what another
profile holds is not told here (D134).

### Restoring at startup

**Status: built 2026-12-07 ([D73][dr], proposed;
`kyubi_matrix::account::manager::Manager::restore_listing`).** For each
enabled registry entry of a profile, when the profile is activated
([D134][dr]; one profile at application start), at once or, where
`privacy.timing.within_profile` is on for the account, after an
independent random delay ([D11][dr]). `kyubi-core` computes the order
and every delay from two inputs: a random seed for each account, which
`kyubi-matrix` draws from the OS, and
`privacy.timing.startup_delay_max_secs` (default 30), which `kyubi`
resolves at start. This paragraph said one seed for all accounts until
2026-12-05; a seed for each account is how `startup_schedule` was
verified ([verification.md](verification.md#11-timing-schedule),
readings of 2026-12-05). The shell only waits ([D15][dr],
[Timing linkage](#timing-linkage-d11)). Tested in the live window since
2026-12-14 (M6 17A): the T1b test
`with_the_window_relaunched_its_accounts_return_to_the_rail_and_sync`
relaunches the automation build on a root with two accounts and finds
both back on the rail, syncing.

As built, the restore answers twice (2026-12-19). First the registry's
rows, at once, in `order`, before any key is read: each account is on
the rail in the state `at_restore` gives an enabled entry whose keys are
there, `Starting` (`Paused` for a disabled one), and the window restores
its saved layout from these rows, so a keyring that waits for the user
holds nothing back. Then the keys are read when the window opens, before
the delays: each account's real state, as `at_restore` gives it (AS-9),
comes as its first event, so a locked account shows as locked before any
delay ends, and its user ID comes with the second answer. Only the
accounts the core puts in `Starting` are scheduled. The keys of an
account that rests, and of the accounts of other profiles, give its name
and nothing else, and are dropped at once
([D597, D793](architecture.md#decision-records)). The restore runs once
per run: a second call gives no answer, and the window then neither
restores nor saves its layout
([ui-and-keyboard.md](ui-and-keyboard.md#persistence)). Each scheduled
account then waits its delay, counted from the schedule's start, before
its connect gate is asked (`after_bridge`; no account holds a lease from
the `kyubi-tor` supervisor yet, so a `tor` account waits for Tor) and
anything of it is built. Its client takes the settings its own scope
resolves (`security.encryption.backup_download`,
`messages.threads.subscriptions`). Then:

1. Read the store key and the serialized session from the keyring, or
   the session from `session.enc`. If either is missing or the keyring
   is locked, the account is `Locked`. Its panels show a locked
   placeholder, with an unlock action (the Argon2id passphrase fallback
   of [D14][dr]) and a "log in again" action, which creates a new device
   and replaces the old store, since the old crypto store cannot be
   opened without its key.
2. Build the `Client` as step 5 of
   [Adding an account](#adding-an-account) rebuilds it, from the same
   directories and with the account-stage `kyubi-net` client, but with
   the sliding-sync version taken from the `/versions` answer the
   account's store holds, so the build needs no network
   ([Q71](open-questions.md#settled-by-a-test-or-prototype), answered by
   a test 2026-12-07). A server whose answer lacks simplified sliding
   sync makes the account `Unsupported` (`after_server_check`).
3. `client.restore_session(session)` (client/mod.rs L1848).
4. Start `SyncService` and `RoomListService` and replay the saved
   layout's panels for that account.

### Token refresh and server-side sign-out

**Status: proposed.** The actor subscribes to
`client.subscribe_to_session_changes()` (client/mod.rs L4055).
`SessionChange` has two variants *[source]* (L190):

- `TokensRefreshed`: write the new `Client::session()` to the keyring at
  once. A lost refresh token signs the account out. The SDK's channel
  holds one change (authentication/mod.rs L125), so a second change sent
  before the first is read replaces it; the actor then writes the
  session, since the lost change may have been a refresh, and keeps
  listening (2026-12-16). When the actor stops, the task ends only after
  the write it is in and after a change that still waits, so a token
  refreshed as kyubi quits is saved, and nothing is written after a
  removal has deleted the account's secrets.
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
`SoftLoggedOut` and `SignedOut`. Built 2026-12-05: the actor asks the
function with the state it holds and publishes the answer, and a later
report of the sync service does not replace a signed-out state. It does
not yet stop its send path by the state: the requests fail on the
rejected token ([TODO.md](../TODO.md)). Documents that cite the
transition, such as [verification.md](verification.md) and
[implementation/matrix-sdk.md](implementation/matrix-sdk.md), point
here.

### Removing an account

**Status: proposed.** "Remove account" signs this device out and deletes
everything kyubi holds for the account.

1. **Key-loss check.** If
   `client.encryption().recovery().is_last_device()` is true and
   recovery is not set up, the dialog says that encrypted history
   becomes unreadable everywhere, and offers to set up recovery first.
   *Built, 2026-12-13 (M6 task 9B):*
   `account_removal::SetUpRecoveryFirst` (`alt-r`) closes the dialog and
   sets recovery up in the account's verification panel; the removal is
   then run again. *Built, 2027-01-02 (D1421):* where recovery is set up
   and some keys are not in the backup, the dialog says that instead,
   also where this is not the last device, and offers to save the keys
   to a file first (`account_removal::ExportKeysFirst`, `alt-e`). Kyubi
   waits up to five seconds for an upload under way before it counts
   them.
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
5. Delete `<data>/accounts/<acct-id>/` (stores, caches and
   `session.enc`), `<cache>/accounts/<acct-id>/`, and the account's
   keyring entries or its keys in `<data>/keys.enc`.
6. Delete `<config>/accounts/<acct-id>/`, if an old plain settings file
   is still there. The account's settings went with its data in step 5.
   Until 2026-12-23 the dialog offered to keep them; a sealed file bound
   to the old `acct-id` is of no use to a new one ([D620][dr]).
7. Rows that the removed account decrypted for other accounts through
   the key pool revert to undecryptable, because their plaintext lived
   only in memory
   ([When the pool is off](#when-the-pool-is-off-or-an-account-is-not-available)).
8. Delete the registry entry.

"Forget locally" does steps 3–8 without step 2. It exists for a
homeserver that is gone or unreachable. The dialog says that the device
stays on the server until another client removes it.

Whether a removal begins, which step comes next and what a failed step
does are `kyubi-core` decisions ([D15][dr];
[verification.md §20](verification.md#20-storage-decisions), ST-13 to
ST-17, specified and verified 2026-12-07).
*Built, 2026-12-07 (M6 R6-A):* the account manager holds the process's
one `Removals`, and `kyubi_matrix::account::removal` carries out each
step for its ticket's account alone: the sign-out and the stop through
the account's own actor, the deletions on a blocking thread, the
registry entry through `AccountBook::remove`, which leaves the other
entries' `order` alone; the account manager's dialog in `kyubi-ui`
starts the run and closes the account's panels (TODO.md, "Removing an
account"). "Remove account" run again after its sign-out succeeded fails
at the sign-out, so only "Forget locally" finishes it
([Q210](open-questions.md#for-the-user)). One removal runs at a time
([D11][dr]), a step that fails ends it with the registry entry in place,
and "Remove account" does not begin with the keys at stake unless the
user confirmed. That section departs from the list above in three
readings, which [Q193](open-questions.md#for-the-user) puts to the
owner: within step 5 the keyring entries are deleted before the
directories, the question of step 6 is asked in the dialog before
anything is done, and step 7 is what the key pool does by itself when
the actor stops.

### Editing an account

**Status: decided** ([D540 to D544][dr], 2026-12-23), with the choices
those records call proposed. The account manager's page of an account
edits it. The core's part is component 121
([verification.md](verification.md#121-editing-an-account)).

- **Restarting in place.** `Manager::restart` serves a changed
  connection and a new Tor circuit. It stops the actor and waits for its
  answer, which comes after the account's runtime and Tor slots have
  ended; writes `network` to the registry if it changes; and starts the
  account from the registry as at application start, without a delay.
  The key table (`KeyTable`: the interners of rooms, people, threads and
  files, without the rows) goes from the old actor to the new one. The
  window ignores what the old actor still says.
- **Devices.** `account/devices.rs` asks `Client::devices()`, joins the
  answer with what the crypto store says of each device, and gives the
  window numbers, not device IDs. Renaming is `Client::rename_device`,
  taking a name away the steps of [D545][dr], signing out
  `Client::delete_devices`. When an identity changes, who vouches for
  each device (D1300) is read again from the crypto store alone.
- **Deactivating** is `Account::deactivate`, on the account's own
  client, with no identity server named.
- **The server's challenge.** `delete_devices` and `deactivate` may
  answer the first request with a user-interactive challenge. Only the
  password stage is answered; a server that offers none is said to need
  another client.

### Signing out everywhere

**Status: proposed** ([D543][dr]). "Sign out everywhere" applies to one
account and is never fanned out to several ([D11][dr]). It is two steps
of the account's page: sign out all other devices, then
[remove the account](#removing-an-account), which signs out this one.
The account's dehydrated device is one of the devices listed.

## Several accounts in one window

The interaction design follows SchildiChat Revenge: one merged room
list, filterable by account, and every room-list entry, panel and
composer marked with its account
([research/prior-art.md Part 1, lesson 1](research/prior-art.md)). The
keymap, layout and view details are in
[ui-and-keyboard.md](ui-and-keyboard.md). This section fixes the rules
those views follow.

### Account markers

**Status: proposed**, and the name decided
([D96](architecture.md#decision-records)); its colour decided by
[D140](architecture.md#decision-records). Each account has a marker made
of its name, its colour, an optional short tag and its avatar. The name
is drawn as the user ID. The registry's `label`, "Account N", stands in
for it in accessible labels and the snapshot, and wherever the user ID
is not known. The tag is a 1–3 character text, the account-scope setting
`accounts.names.tag` ([configuration.md](configuration.md#account)), not
stored in `accounts.enc`. The avatar is fetched through that account's
own client ([Avatars](ui-and-keyboard.md#avatars)). Colour is never the
only signal: wherever a marker appears, its avatar, tag or name is there
too, so the marker works in high-contrast themes and for colour-blind
users. Where an account sends, in a composer, its user ID is written out
beside the avatar (D92).

**The colour is the account's identity colour, or none** (D140). An
element that marks an account takes the identity colour of its user ID
(D116, [Hashed colours](ui-and-keyboard.md#hashed-colours)) where its
switch in `appearance.identity_colours` is on and the user ID is known,
and is neutral otherwise: a fallback avatar a plain raised tile under
muted ink, a swatch, mark or bar the theme's muted text colour (D127).
No colour comes from the account's place in the list, so reordering or
removing accounts changes no account's colour, and an account has one
colour everywhere. There is no palette of account colours and no setting
that picks one: the theme tokens `account_1` … `account_8`, the setting
`accounts.marker_color` and its `auto` choice by position (component
22's MK-1 to MK-3) were removed on 2026-12-21. A settings file that
still sets `accounts.marker_color` loads, with the reader's
`unknown-key` warning for that key.

A marker appears on every room-list entry, every panel's tab and header,
every composer, every notification (by default), every verification
prompt, every invite, and every command-palette entry whose action
applies to one account.

Built (M3, 2026-12-01; colour since 2026-12-21, D140): the navigator,
timeline headers, composers, tabs, the status bar, the account manager
and the verification panel draw the identity colour or neutral, tag and
label as
[ui-and-keyboard.md](ui-and-keyboard.md#account-identity-markers)
describes. Notifications and the rest come with their views.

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
  an invite as the wrong account is hard to undo. Since 2026-12-22 the
  invitation's page names the account that way beside its buttons
  ([D280](architecture.md#decision-records)), and since 2026-12-23 so
  does its row in the inbox, where several accounts are live
  ([D437](architecture.md#decision-records)).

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
to it. Space edits (adding a room to a space, removing one) are actions
in one context, and kyubi asks which account performs them, offering
only accounts with the needed power level. The union of children and the
power-level check are `kyubi-core` decisions over the power levels and
child lists each actor reports. The power-level check is
`kyubi_core::room_list::space_editors` and `space_edit_permit` (RL-7 and
RL-15, [verification.md §14](verification.md#14-room-list), verified
2026-12-04, not yet called). The union went with the space list view
([D59][dr]).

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
one is set, and the user ID. The `composer::SwitchAccount` action cycles
through the local accounts joined to that room. Switching does not
relabel the composer. It
**re-opens the panel in the other account's context**: that account's
timeline, its draft and its read state. What the user sees is then
exactly what the sending account sees: what it decrypts itself, and,
under the shared-key badge, what the key pool decrypts for it
([The local key pool](#the-local-key-pool)). A non-empty draft stays
with the account it was written in. Carrying it over takes an explicit
confirmation.

### Never sending from the wrong account

**Status: proposed.** The rules below are layered, so that no single bug
sends from the wrong account.

1. **Binding.** A send command carries the composer's `acct-id`. It goes
   only to that account's actor. The send-as check is a `kyubi-core`
   function ([D15][dr]). The actor passes it the command's `acct-id` and
   room, its own `acct-id`, and its account's membership in the room.
   The check returns a send permit bound to that (account, room), or a
   refusal when the `acct-id` is not the actor's own or the room is not
   joined. The permit is a capability token like the key-pool permit:
   private fields, no public constructor. The actor's send path takes
   one by value, so it cannot send without the check.
2. **No cross-context composition.** Reply, quote, edit and react act
   only on events from the same context. The send-as check refuses a
   relation whose target event belongs to another context. "Reply as
   another account" re-opens the target event in the other account's
   context first. Replying to, quoting or reacting to a row the key pool
   decrypted asks for confirmation each time
   ([Acting on a pooled message](#acting-on-a-pooled-message)).
3. **Forwarding** (built 2026-12-22,
   [D252](architecture.md#decision-records)). Forwarding from context A
   to a room through account B shows B's marker in the picker, and the
   message waits in B's composer until the user sends it. Media is
   **re-uploaded through B's client** with fresh encryption keys.
   Reusing A's `mxc://` URI, or A's file key, would tie B's message to
   A's upload. Only within one account can a setting allow that
   ([D1372](architecture.md#decision-records)).
4. **Confirm-before-send.** The setting `writing.composer.confirm_send`
   (`never` | `first-in-session` | `always`) requires a confirmation
   that names the account. It is off by default and meant for accounts
   the user labels sensitive. Whether a given send needs the
   confirmation, from the resolved value and whether this session has
   already confirmed one, is part of the `kyubi-core` send-as check.
5. **Visual difference.** The composer's accent bar is in the account's
   identity colour, or neutral with `composer_accent` off
   ([Account markers](#account-markers), D140), and its placeholder text
   names the account's user ID and the room's address, or in a direct
   room the other people's user IDs (D92, D104). A draft stands alone:
   the avatar and the colour still name the account.
6. **Read-only.** With `writing.composer.read_only` on for a room, a
   space, an account or a profile, the account only reads there
   ([D350](architecture.md#decision-records)). Its actor refuses every
   command that others in the room would see, before the send-as check,
   and also while the setting cannot be read; read receipts go out
   private and typing notices not at all. An edit, a deletion and
   sending again are refused as a message is; what was never sent may
   still be taken back. Joining, leaving, reporting and verifying stay
   possible. What is refused is the core's `act_check`.
7. **Paste check.** Kyubi remembers which account the last copy was made
   as, and `writing.composer.paste_check` (`other-account` |
   `other-profile` | `never`) has a timeline or thread panel of another
   account ask before that text is pasted there
   ([D351](architecture.md#decision-records)). By default only accounts
   of different profiles ask. When to ask is the core's `CopyNote`.
   Vim's registers belong to one account, so text gets from one account
   to another through the clipboard alone, and a put from it asks as a
   paste does ([D562](architecture.md#decision-records)).

*Built, 2026-12-22 (items 6 and 7, D350 and D351, both proposed).* The
gate is `kyubi_matrix::account::read_only`, whose `match` names every
command of the actor. In the window a line, "Read-only as" and the
account, stands in place of the composer
([ui-and-keyboard.md](ui-and-keyboard.md#the-composer)), and the actions
that would write say why they do nothing. The note of a copy is
`kyubi_ui::paste_check`: the account, its profile and a hash of the text
under a key made at random for the run, in memory alone.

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
  own room data. Each account has its own mute, which is its
  notification level ([D504](architecture.md#decision-records)), and its
  own do-not-disturb, both set at account scope.
- **Totals.** The window's title and the badge on the taskbar's icon
  show how many unread messages notify, over every profile whose
  accounts run or, with `notifications.taskbar.badge_profiles` at
  `shown`, the one the window shows
  ([D830](architecture.md#decision-records)). A room that several
  accounts of a profile are in counts once. The profile switcher shows
  the same total for each profile, muted rooms and accounts left out; a
  room with a louder level of its own counts in a muted account too
  (D504, D1240). Opening the account manager breaks the total down by
  account (not built).
- **The icon** shows the total as a number or a dot, or nothing
  (`notifications.taskbar.badge`), and flashes when a notification is
  shown while no window of kyubi is active
  (`notifications.taskbar.flash`,
  [D831](architecture.md#decision-records)). How each desktop is told is
  [D832](architecture.md#decision-records).
- **OS notifications** show the account's user ID by default
  (`notifications.details.show_account`; one that several accounts share
  names them by their labels, so that no single record ties their user
  IDs, [D96](architecture.md#decision-records)). The body follows the
  privacy defaults: "New message", without the sender or the text.
  `notifications.details.content` at `full` shows the text, that of
  encrypted messages included unless
  `notifications.details.show_encrypted_text` is off
  ([D503](architecture.md#decision-records),
  [privacy-and-security.md](privacy-and-security.md)). Activating a
  notification opens the panel in the notifying account's context.
- **Deduplication.** When two local accounts receive the same event
  (same event ID in a shared room), kyubi shows one notification with
  both markers. The deduplication is local and sends nothing.
- **Own accounts.** Events sent by another local account's user ID do
  not notify by default
  (`notifications.messages.from_own_accounts: false`). Mentions of one
  local account by another follow the same setting.

*Built (2026-12-05, [D62][dr]):* each account's actor reports the facts
of every event its push rules flag, with the event and the sender
interned once for the whole profile so two accounts name one event
alike, and each window's notifier asks
`kyubi_core::notify::decide_notification` and posts the answer through
GPUI's system notifications. Mute, do-not-disturb and the totals are not
built yet ([TODO.md](../TODO.md), desktop notifications).
*Built (2026-12-05):* "do not disturb" as the session toggle of
`notifications.messages.enabled` (`notifications::DoNotDisturb`; with
`minutes`, timed since 2026-12-07, ended by a process-wide timer when
the core's `dnd_holds` says it no longer holds, NT-17), and the window
title showing the core's `badge_total` over each account's unread
highlights. *Built (2026-12-13):* the notification path asks `dnd_holds`
rather than trusting the toggle alone. The window's notifier passes its
answer as the core's `do_not_disturb`, and the loop that serves the
actors' settings lookups ends a timed one whose minutes are over before
it resolves anything, so an event that arrives after the end is not
silenced while the timer waits for its next tick. Each window's status
line says when a timed one has ended. Mute has no setting yet
([Q148](open-questions.md#for-the-user)).
*Built (2026-12-23, [D830 to D832][dr]):* the badge and the flash. The
stage counts again whenever a workspace, the settings or what the window
shows changes, and sets the title; `kyubi_ui::taskbar` holds the state
of the one icon and tells the system in a task of its own.
*Built (2026-12-23, [D432][dr]):* where several messages of a room
arrive at once, the sync brings the newest alone and says that it was
cut short. The account then asks for the others
(`GET /rooms/{roomId}/messages`, by the event cache) and reports them as
if the sync had brought them, before the newest (NT-27 to NT-29). It
asks about one room at a time, and only in rooms the session heard of
before and that are not known to be muted.
*Built (2026-12-23, [D434][dr]):* once a session, after its first sync,
each account looks for the messages that waited since before it, in the
rooms that may hold one, back to where the user stopped reading. What it
finds goes to the inbox alone and notifies nobody. What the account
sends itself, from any device, counts as having read up to there
([D433][dr]). *Built (2026-12-05):* nothing that an account's first sync
of a session delivers is reported, so the backlog of that sync does not
notify (NT-10 of
[verification.md](verification.md#10-notification-decision)). Later
responses can still bring old events of rooms the session had not seen.
*Built (2026-12-06, [D65][dr]):* an event whose `origin_server_ts` is
older than the session's start is not reported either (NT-16), which
answers [Q147](open-questions.md#for-the-user); the rule compares the
sending server's clock with this machine's.
*Specified (2026-12-07, [D69][dr]):* the rule allows five minutes of
clock difference: an event is held back only when it is more than five
minutes older than the session's start. *Built (2026-12-06, [D66][dr]):*
an account's mute is the account-scope setting `notifications.muted`.
Its actor reads it with the other notification settings of each event's
(account, room), so a muted account's events are silent (NT-1); a value
that cannot be read reports nothing, as NT-12 does for the others. The
window reads it with the account's marker, so the badge total leaves the
account out (NT-5); there a value that cannot be read counts as not
muted and the status line says so. Its push rules on the homeserver are
not touched. *Superseded 2026-12-23 ([D504][dr]):* `notifications.muted`
is gone, and an account is muted by `notifications.messages.level` at
`mute`. *Built (2026-12-22, [D430, D431][dr]):* the inbox
([ui-and-keyboard.md](ui-and-keyboard.md#the-inbox)) keeps the same
facts in the window, whether or not they notified. Each actor also
reports, from its own sync and store and with no request, how far the
account has read each room (its own receipts, sent from any device),
each deletion of a message, and each room's latest activity and whether
its push rules silence it. `Command::MarkRead` is the one thing the
inbox sends: a receipt for each room named, and one for each of its
threads with a message in the inbox or a reply newer than the rest of
the room. A time ahead of this machine's clock counts as now, or one
message dated years ahead would make all later ones count as read.

#### Levels

**Status: decided** ([D500, D501 and D502][dr]). How much a room
notifies is `notifications.messages.level`, resolved for the room as
every setting is: its own value, its space's, the account's, the
profile's, that of all profiles, then the default, "Mentions and
keywords". A push rule that another client set for the room counts where
the room has no value in kyubi, unless the user left it behind there
(`notifications.messages.follow_other_apps`, [D1444][dr]), and a direct
room without either has `notifications.messages.direct_level`.

- **What notifies.** For each message the actor asks the push rules as
  they would stand without rules for that room and with the default ones
  for ordinary messages on, and gives the core what they say. The core
  says whether the level lets it through, before the notification
  decision above. So the homeserver's own defaults hide nothing from a
  room at "All messages", and a room at "Mentions and keywords" stays
  quiet though the homeserver would notify.
- **What came before its key.** A message that cannot be decrypted yet
  waits (`account/late_keys.rs`) where the level would let it through
  only if it mentions the user. matrix-sdk decrypts it when the key
  arrives and says so, and the push rules are asked again.
- **What is marked.** A number counts what notifies at the room's level
  (D1145), a dot says that something else is unread; "no unread dot"
  leaves the dot out and "Mute" both. A space sums up the rooms in it,
  each once.
- **Messages to everyone** ([D506][dr]). Where a rule for `@room`
  decided about a message, the actor asks the push rules a second time
  without the two for `@room`, and the core says which answer counts by
  `notifications.messages.room_mentions`. matrix-sdk counts `@room` and
  personal mentions in one number, so `account/everyone.rs` goes over
  the same events of the event cache as the SDK did, from the newest
  back to where its count starts, and finds those to everyone alone.
  Each room and thread reports both numbers, and the core takes one off
  the other in the window, so a change of the setting shows at once.
  Like the SDK's number, this one is over the events that are loaded:
  right after a start that may be the newest few.
- **Replies of older clients** ([D509][dr]). Before the push rules are
  asked about a message, the core says where in its `body` the reply's
  own text begins, and they are asked about a copy that begins there.
  Whether the reply answers the account is read from the event cache and
  its store by the answered event's sender; nothing is requested. The
  same walk that finds the messages to everyone finds those matrix-sdk
  counted for their quote alone, and the number a room or a thread
  reports is without them. The row of such a message is no mention. A
  homeserver goes on counting it in a room without encryption, which the
  inbox allows for when it compares the two.
- **What is sent.** Nothing. The level is a setting of this computer,
  sealed for a room or a space (D146), and the push rules are read from
  the local store.

#### Timed mutes, quiet hours and reasons

**Status: proposed** ([D340, D341 and D342][dr]), built 2026-12-22. The
actions and keys are in
[ui-and-keyboard.md](ui-and-keyboard.md#quiet).

- **A timed mute** silences one room, or one account, for a number of
  minutes, until the next 08:00, or until it is taken off. It is kept
  sealed in the account's own store and ends by the wall clock. The push
  rules on the homeserver are not touched.
- **Quiet hours** are the settings `notifications.quiet.hours`,
  `.quiet_from`, `.quiet_to`, `.quiet_days` and `.quiet_whole_days`,
  resolved for the event's (account, room).
- **The decision.** `kyubi_core::quiet` asks the notification decision
  first, and silences what that would show while a mute or quiet hours
  hold. An event the decision silences anyway keeps that reason.
- **The total.** The highlights of a muted room are left out of the
  badge total, and so are those of an account whose timed mute holds.
  Quiet hours take nothing out.
- **On screen already** ([D508][dr], built 2026-12-26). What would be
  shown of a message that the user can see is held back last, after the
  mutes and quiet hours: `kyubi_core::quiet::on_screen` reads which
  panels the window shows, whether each stands at its newest message,
  and when the window was last touched. A message is on screen for every
  account of the profile where one shows it. Dots, numbers and the inbox
  do not change by it.
- **"Does this notify?"** answers for a message with what was decided
  when it came, and with the room's level or the push rule that leaves
  it out where nothing was decided; for a room, with what would happen
  to a new message now.

### No side effects across accounts

**Status: proposed ([D11][dr]).** An action in one context has no
automatic effect in another.

- Reading a shared room in A's context does not mark it read for B.
- Receipts and typing notices go only from the focused panel's account
  ([D11][dr]). Which account may send one is a `kyubi-core` decision
  over the focus and the panel's context ([D15][dr]):
  `kyubi_core::send::receipt_permit`
  ([verification.md §9](verification.md#9-sending-account-checks),
  verified 2026-12-04). It issues a permit for the focused panel's
  account, room and thread or main timeline ([D61][dr]), or none, and an
  actor sends a receipt only with that permit. `kyubi-ui` asks it
  through `ReceiptWatch::step` (SA-13) after every change of focus,
  rows, window activation or draft.
- Joining, leaving, muting or favouriting a room, and accepting an
  invite, act on one account: the panel's, or the one the navigator
  browses ([D280](architecture.md#decision-records)). "Leave with all my
  accounts" exists only as an explicit action. It runs the leaves one
  after another, separated by random delays that `kyubi-core` computes
  ([Timing linkage](#timing-linkage-d11)).
- Settings at account, space and room scope belong to one `acct-id`. A
  shared room has one room table per account
  ([configuration.md](configuration.md#scopes)).

## Encryption per account

Each account is a separate cryptographic identity: its own device keys,
cross-signing keys, secret storage, recovery key and key backup. kyubi
never copies secret storage, recovery keys, cross-signing private keys
or room keys between accounts. The key pool decrypts with another
account's keys inside that account's own client, and MSC4268 on invite
is the one route by which room keys reach another account
([Sharing room keys between own accounts](#sharing-room-keys-between-own-accounts),
[D46][dr]).

### Settings fixed when the Client is built

**Status: proposed.** These come from the resolved account-scope
settings when the actor builds the `Client`. Their SDK types are in
[encryption/mod.rs L265](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L265)
*[source]*.

| SDK setting | kyubi default | Reason |
|---|---|---|
| `EncryptionSettings::auto_enable_cross_signing` | `true` | Every account gets an identity. Without one, MSC4268 sharing and identity-based key distribution cannot work. |
| `EncryptionSettings::auto_enable_backups` | `true` | A new device can read old history. Pooled decryption writes no key into a store, so nothing pooled reaches a backup ([Backups and their download](#backups-and-their-download)). |
| `EncryptionSettings::backup_download_strategy` | from `security.encryption.backup_download`: `once` (default) is `OneShot`; `once-and-per-message` is `OneShot` plus kyubi's own per-message download ([D391][dr]) | [D46][dr]: the whole backup is downloaded once after recovery, so a pooled decryption never fetches from the decrypting account's backup. The earlier design picked `AfterDecryptionFailure`. `Manual` is the SDK default. The mapping and its alternative are in [Backups and their download](#backups-and-their-download). |
| Recipient strategy (`CollectStrategy`) | from `security.encryption.send_to`: `cross-signed-devices` (default) is `IdentityBasedStrategy` | MSC4153 ([below](#excluding-insecure-devices-msc4153)). |
| `DecryptionSettings::sender_device_trust_requirement` | from `security.encryption.receive_from`: `any-device` (default since [D135][dr]) is `Untrusted` | MSC4153 and D135: the row shows the SDK's shield instead of hiding the message. |
| Share history on invite | on | MSC4268, [D12][dr], kept by [D46][dr]. |

*Built, 2026-12-02 (M5).* `kyubi_matrix::account::build_client` passes
these values. `security.encryption.send_to` is registered (2026-12-21,
D135) and reaches the builder as `ClientSpec::send_to` the way
`security.encryption.receive_from` does below.
`security.encryption.receive_from` is registered (2026-12-12) and
reaches the builder as `ClientSpec::receive_from`, resolved in each
restored account's own context and in the window's profile for a new
login; it is read when the account starts, so a change applies at its
next start, which the settings editor says beside each of these settings
(restarting the actor on a change is not built, TODO.md).
`security.encryption.backup_download` reaches the builder as
`ClientSpec::backup_download`, resolved for the window's profile when
the account manager adds an account. Both of its values build with
`OneShot`; the per-row fetch that `once-and-per-message` adds is the
account's asker's, as `Options::backup_download` says
([Backups and their download](#backups-and-their-download)).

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
  3. **Reset the identity**, when neither is left
     ([Resetting the identity](#resetting-the-identity)).
- A device logged in by QR (MSC4108) receives the secrets during login
  and skips this step.

Until the device is verified, it cannot send encrypted: under
`IdentityBasedStrategy` (`security.encryption.send_to`'s default)
matrix-sdk 0.20.0 refuses to encrypt from a device its own identity has
not signed (`SendingFromUnverifiedDevice`; `CrossSigningNotSetup`
without an identity). *Built (2026-12-06):* the row of such a send fails
with the reason the send queue gives (`SendState::Failed(SendFailure)`
in `kyubi-matrix`, from the SDK's `QueueWedgeError`), and its label says
"not sent: this device is not verified". It happens on a second login of
a user whose identity an earlier session bootstrapped and kept the
private keys of, whether or not that session logged out: the T1a test
`e2ee::a_second_device_that_is_not_verified_says_why_its_send_fails`
reproduces it.

*Built, 2026-12-02 (M5), for password logins; changed 2026-12-17.* The
onboarding client is built with `auto_enable_cross_signing` and
`auto_enable_backups` off. With them the SDK starts on both as the login
is answered, in a task nothing can stop, so a login that gave another
user than the one typed could leave that user's account with a
cross-signing identity whose private keys nobody has. `login_password`
compares the users first. It then waits for the task the SDK starts in
any case (`wait_for_e2ee_initialization_tasks`), which only reads, and
calls `bootstrap_cross_signing_if_needed` with the login's password for
the server's challenge, before it drops the onboarding client: the
account's client has no password. If that fails, the account is kept
with its device unverified (`account.identity_failed` in the log). The
account's client, built with both settings on, creates the first key
backup as it restores the session. The identity therefore travels the
onboarding route
([privacy-and-security.md](privacy-and-security.md#egress-inventory),
row 2), on the throwaway slot for a Tor account. Against tuwunel v2.1.0
the device ends cross-signed, which the actor reports as
`DeviceStatus::Verified`. The T1a tests in
[testing-and-automation.md](testing-and-automation.md#e2ee-scenarios)
show it. The identity-reset dialog is not built.

*Built (2026-12-13, M6): the marker's states.* Where the rail, a
timeline's header and its composer's header draw an account's marker,
they add "unverified device" while the actor's `DeviceStatus` is
`Unverified`, and "recovery not set up" or "recovery incomplete" while
its `RecoveryStatus` is `Disabled` or `Incomplete`: since 2026-12-17 as
one shield with the words in its tooltip, and at the end of the rail
entry's and the header's accessible labels. Each is the name of one
value of one status, read one to one (`kyubi_ui::workspace`'s
`verification::CryptoMark`): no state is weighed against another, both
show when both hold, and a status not yet reported shows nothing. The
snapshot gives them as the account's `marks` (automation protocol 20).
The space browser's and thread panels' markers do not draw them yet.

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

*Built, 2026-12-23: the account asks for its own user's keys again*
(`account/actor/own_keys.rs`). It does so for two reasons, decided by
one rule of the core ([IR-20 to IR-26](verification.md)): once, 5
seconds after it came online, since a device the user added while it did
is otherwise unknown to it ([D396][dr], bug
[B457](bug-ledger.md#entries)); and up to twice where the own device
reads as unverified although the account holds its self-signing key,
which also signs the device if the server has it unsigned ([D393][dr],
bug [B336](bug-ledger.md#entries)). Online is a run's first sync answer,
sync's return after it had failed, and its first answer after a reset or
after the Tor helper came back.

Backups belong to their account. The key pool copies no key, so another
account's keys never reach this account's backup ([D46][dr],
[Backups and their download](#backups-and-their-download)). A room can
be [left out of the backup](#rooms-left-out-of-the-backup).

*Built, 2026-12-02 (M5), in the actor.* The command `EnableRecovery`
calls `recovery().enable().wait_for_backups_to_upload()` and answers
once with the recovery key, a `RecoveryKey` whose `Debug` prints
nothing. `Recover` calls `recovery().recover(key)`; under `OneShot` the
SDK downloads the whole backup before that call returns. Since
2027-01-02 both run beside the account's other commands
([D1368](architecture.md#decision-records)). The actor streams the
recovery, backup and own-device states as `AccountEvent::Recovery`,
`Backup` and `Device`.

*Built, 2026-12-07 (M6): the key's one-time display and its field.* In
an account's verification panel, `shift-r`
(`verification::SetUpRecovery`) sends `EnableRecovery`, and the panel
holds the `RecoveryKey` it answers with and shows it once, in a dialog
whose accessible label is fixed. The key itself is drawn as plain text,
which has no accessibility node. `c` (`CopyRecoveryKey`) copies it only
through `kyubi_ui::secret_clipboard`, marked as sensitive, and the
clipboard is cleared `privacy.clipboard.secret_clear_secs` later (45
seconds by default) if it still holds the copy. Where the marking is not
built (macOS, Linux) the copy is refused
([privacy-and-security.md](privacy-and-security.md#clipboard)). `d`
(`DismissRecoveryKey`) drops the key, and so do closing the panel and
removing the account, which also drops its flows and an open field. `e`
(`EnterRecoveryKey`) opens a masked field that publishes no value
(`with_value_exposed(false)`). `enter` (`SubmitRecoveryKey`) sends what
it holds as `Recover` and clears it, and `escape` closes it. Neither the
key nor the field's text reaches the snapshot, a log line or an error.
The view test `the_recovery_key_is_shown_once_and_never_snapshotted`
checks the snapshot and GPUI's clipboard for the key. The marker states
are built (2026-12-13,
[Cross-signing bootstrap](#cross-signing-bootstrap)), and so is the
`is_last_device()` check, which the reset's question reads (2026-12-22).

### Resetting the identity

**Status: decided ([D390][dr]); the choices it lists as proposed are
proposed.** A reset is the way out for a user who has no other verified
device and no recovery key: the account gets a new cross-signing
identity, signed for by the login, a new key backup and a new recovery
key. What it costs is said before anything is sent: encrypted messages
this device cannot read stay unreadable for good once the old backup is
gone, the user's other devices have to be verified again, and everyone
who verified the user sees that their identity changed.

**The order.** Nothing is deleted until the server holds the new
identity. Up to 0.20, matrix-sdk's `Recovery::reset_identity()` deleted
the key backup and switched secret storage off *before* it asked the
server to take the new keys, so a user who then cancelled, mistyped the
password or lost the connection had lost the backup and still had the
old identity. 0.21.0 has Kyubi's order (`encryption/recovery/mod.rs`
L440–482 *[source]*). Kyubi still does not call it, since it makes all
its calls in one go: here the core decides each, a run can be stopped
while the server waits for the user, and a step that failed is tried
again by itself. The steps:

1. `Encryption::reset_cross_signing()` makes new keys and offers them to
   the server. The keys are written to the store only once the server
   took them (`UncommittedCrossSigningReset::commit` *[source]*).
2. If the server wants the user to authenticate, the user gives their
   password, or approves the reset on the server's own page (`m.oauth`).
3. Once the server took the new keys, this device is signed with them,
   if the SDK has not done so already.
4. The old backup is deleted (`Backups::disable_and_delete`). Its key
   cannot be read with the new identity, and a device the user lost may
   still hold it.
5. `Recovery::enable()` makes a new backup, which this device fills with
   every room key it holds, and new secret storage, and answers with the
   new recovery key, shown once.

**The run.** One reset runs at a time in an account, and
`kyubi_core::identity_reset` decides each move from the run's stage and
what just happened (component 106):

| Stage | What it waits for | What leads on |
|---|---|---|
| none | the user | the user confirms: ask the server (step 1). Refused while a verification between the account's own devices is going or while recovery is being set up or used |
| asking | the server's answer | taken: sign the device. The server wants a password, or an approval: ask the user. It wants something else, or the request failed: the run ends, unchanged |
| password | the user | a password: send it. Cancel: the run ends, unchanged |
| approval | the user | the user says they approved it: ask the server again, until it takes the keys or two minutes have passed. Cancel: the run ends, unchanged |
| checking | the server's answer | taken: sign the device. A wrong password: ask for it again. No approval within the time: back to approval. Stopped: the run ends, as cancelled. Anything else: the run ends, as failed. Cancel: stop waiting |
| signing, deleting the backup, setting up recovery | the server's answers | each in turn; the last ends the run with the recovery key. A failure stops the run at that step. A backup in the way of the new one, which only setting up recovery meets, stops it at deleting the backup |
| stopped | the user | try again: the step it stopped at, and then the ones after it |

- **Unchanged means that nothing was deleted.** Every way a run ends
  before the server took the new keys leaves the backup, secret storage
  and the device's own keys as they were.
- **Sync rests while new keys are offered**, from the request until its
  answer, and goes on after. An answer to a key query that the server
  gave before it took the keys would otherwise make matrix-sdk 0.20.1
  throw the new private keys away (B333). One task of the SDK's outlives
  the pause; if it still did that, the identity is new, the run ends as
  failed or stops while signing, and another reset repairs it.
- **It begins once the client has started.** A reset, setting recovery
  up, using a recovery key and making a new one wait for what the SDK
  does for encryption at a start, which may be making a backup (B334).
- **A cancel during a request does not take the request back.** The run
  remembers it and ends when the answer comes, unless the answer is that
  the server took the keys: then the identity has changed and the run
  goes on to its end, since stopping there would leave an account
  without a working backup. For the same reason nothing can be cancelled
  once the keys are taken.
- **A cancel stops the waiting.** The SDK repeats a request for up to
  two minutes: for an approval always, and for a password when the
  server answers it with a 401 that names no error, as one that wants
  another stage does. A cancel during either tells the SDK to stop, and
  the run ends as cancelled once it has.
- **A request that failed is not called cancelled.** It may have reached
  the server before its answer was lost, so the run ends as failed, also
  when the user had cancelled before.
- **A backup in the way.** The SDK makes no new backup while the server
  has one that this device does not use. If the server made the new
  backup and its answer was lost, every further try would meet it. The
  run then stops at deleting the backup, and trying again deletes it and
  sets recovery up anew. The deletion is ordered by the core as any
  other: the account deletes a backup in no other place of a reset.
- **An answer counts only in the stage that waits for it.** Any other
  changes nothing.

**What the dialog offers instead.** Before the user confirms, the
account reads whether this is its last device
(`Recovery::is_last_device`) and whether recovery exists. The dialog
names the ways that lose nothing: another device, unless the account is
known to have none, and the recovery key, unless recovery is known to be
off. A read that failed counts as "there may be one".

**Where the reset is offered.** Its button is shown while the device is
known not to be verified, or while recovery is incomplete, and not while
a reset runs. A device whose state is not known yet does not show it by
itself. The palette offers the reset for any account.

**What else waits.** While a reset runs, one that stopped at a step
included, the account refuses to set up recovery, to take the recovery
key, to make a new recovery key and to verify this device with another:
each of them writes or reads what the reset is replacing. The core
answers for all four.

**Whether the server took the keys** is read from the crypto store and
not from the call's result alone: `CrossSigningResetHandle::auth`
answers `Ok` both when it finished and when it was cancelled, and an
error when the keys were taken and the upload of a signature after them
failed *[source]*. The own identity's master key in the store is
compared with the one from before the request. Another one, whose
private keys this device holds, means taken, also when the call failed.
The same one does not, also when the call says it succeeded, and neither
does a read that failed. A new key without its private keys is another
client's identity, and does not count. The core decides it from the two
reads and the end of the call.

**Which way to authenticate** is read from what the server offers with
its first refusal: its own approval page (`m.oauth`), else the password
where that alone completes one of the ways, counting the stages the
server says are done. Kyubi offers nothing else, and the run then ends.

**If the answer is lost** on the way back, the server may have taken
keys that nobody holds. The account then still has its backup, the run
ends as failed, and the device shows as not verified after the next key
query; another reset repairs it. After a cancel the SDK does not tell a
lost answer from a stopped wait (`auth` answers `Ok` to both
*[source]*), so a run cancelled while a password or an approval is
checked can end as cancelled there.

**After a restart** no reset runs: where it stood is not stored. The way
on is a new reset, which repairs whatever the first one left. In most
cases its button is there: the device is not verified, or recovery is
incomplete because this device never had the key of the old backup. It
is not there where this device holds every secret, as when it had that
key, or when the old backup was deleted and the SDK made another at the
start. Recovery then counts as enabled, although secret storage still
holds the old identity's secrets. A new recovery key puts that right,
since it writes this device's secrets, and so does a reset from the
palette *[source-read, not tested]*. Nothing tells the user so yet.

**The approval page** is the homeserver's own address, opened in the
system browser by the rules for any link
([privacy-and-security.md](privacy-and-security.md#egress-inventory),
row 5): shown in full, opened only when the user asks, with a warning
for a `proxy` account, and only ever copied for a Tor account. An
address that is no web page's is neither opened nor copied.

**While a reset runs the account counts as having no recovery key** in
"Remove account"'s key-loss check, whatever the SDK says: it says that
recovery is enabled before anybody was given the new key.

**A new recovery key without a reset.** Where recovery is enabled, which
the SDK says when secret storage is set up and this device holds every
secret, a user who lost only the recovery key gets a new one with
`Recovery::reset_key()`: the same identity and the same backup, in
secret storage under a new key. The old recovery key stops working. In
any other state of recovery it is refused, since secret storage is
written anew from this device and a secret it lacks would be lost. When
it fails, the server may have taken the new key all the same, so the
panel says that the old one may have stopped working and to make one
again. That the device is verified is not asked. It is refused while a
reset runs, as above.

*Built, 2026-12-22.* The actor's `Command::ResetIdentity` carries the
user's moves, and `AccountEvent::IdentityReset` says where the run
stands; `account/identity_reset.rs` asks the core and makes the calls.
`Command::RenewRecoveryKey` makes a new recovery key without a reset.
The verification panel asks, shows and offers both
([ui-and-keyboard.md](ui-and-keyboard.md#verification-panel)). The T1a
tests `a_reset_gives_a_new_identity_and_deletes_nothing_before_it`,
`a_reset_that_stops_goes_on_where_it_stopped` (a refused deletion, then
a new backup whose answer the harness relay loses) and
`a_new_recovery_key_takes_the_old_ones_place` run them against tuwunel,
which asks for the password. An approval on a server's page (`m.oauth`)
is tested against matrix-sdk's mock server (T0,
`a_reset_waits_for_the_approval_and_can_be_cancelled`) up to the step
after the server took the keys; against a real server it needs OAuth
accounts (tier T2).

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
  that account's context, with the account marker in its title, behind
  what the user is at ([Q251](open-questions.md#for-the-user); built
  2026-12-22). Several accounts can have requests open at once, and a
  request for account A is never shown in a dialog that could be read as
  B's. On a desktop the QR method is "show QR" (`m.qr_code.show.v1`).
  Scanning needs a camera, which most desktops lack.
- **Other users.** `UserIdentity::request_verification()` sends the
  request in a DM room shared with that user, creating one if needed
  ([users.rs L147–153](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/identities/users.rs#L147)
  *[source]*). kyubi starts this only from a context, so the DM is
  created by the account the user chose.
- Verifying one local account from another has its own section:
  [Cross-verifying own accounts](#cross-verifying-own-accounts-optional-off).

*Built, 2026-12-02 (M5), in the actor.* The SDK's event handlers for
to-device requests (`ToDeviceKeyVerificationRequestEvent`) and in-room
requests (an `m.room.message` of msgtype `m.key.verification.request`)
hand each request to the actor. The actor names the flow with a
`FlowKey`, never its flow ID, device or user, and streams its request
and SAS states one to one as `AccountEvent::Verification`. Every step
needs the user's command: `AcceptVerification`, `StartSas`, `AcceptSas`,
`ConfirmSas`, `CancelVerification`. Nothing advances on its own. Before
each of the five the actor converts the request's state and, once the
flow has one, the SAS's state one to one, asks the verified
`kyubi_core::key_verification` where the flow stands (`flow_step`) and
whether that step takes the command (`permits`), and calls the SDK only
if it does
([verification.md, 25](verification.md#25-verification-actions)). A
refused command is answered with `CryptoError::NotAllowed` and sends
nothing: `ConfirmSas` before the emoji are shown, for example, or any
command once the flow has ended. A request that has moved to SAS gives
its SAS even before the flow's watcher has handed it over. The T1a test
covers own devices over to-device messages, with the refusals at the
`Requested`, `SasStarted` and `SasDone` steps.

*Built, 2026-12-07 (M6): the verification panel.* One panel per account,
in that account's context (`kyubi_ui::workspace`'s `verification.rs`;
view `verification`, key context `Verification`). `verification::Open`
(`space o v`) opens it from any panel bound to the account, or for the
account it names. It lists the account's flows by their `FlowKey`,
oldest first, and shows the account's own-device, recovery and backup
states from `AccountEvent::Device`, `Recovery` and `Backup`. `j` and `k`
select a flow. `a` (`Accept`), `s` (`StartSas`), `shift-a`
(`AcceptSas`), `y` (`Confirm`) and `x` (`Cancel`) act on the selected
flow. The panel asks the core's `allowed` which actions to offer and
draw, and `permits` before it sends a command, so an action the step
does not take sends nothing, even before the actor's own check. The
emoji are drawn and given in the snapshot in clear, as the user compares
them. In a members view, `shift-v` (`members::RequestVerification`) asks
the selected member to verify, through the panel's account
(`RequestMemberVerification`), and opens that account's panel, where the
flow appears once the actor answers. Not built: opening the panel when a
request arrives. Focus moves only on the user's action, and the layout
core has no open that leaves focus where it is, so an arriving request
leaves a notice that names the account (TODO.md, Encryption in the UI).
The view test `a_verification_is_accepted_and_its_emoji_confirmed`
(`kyubi-ui`, `verification_tests.rs`) accepts a request, starts SAS,
compares the emoji through the snapshot and confirms, all through the
named actions, with refused actions sending nothing. The T1b half runs
in the window since 2026-12-14 (M6 14C and 17A): two gui tests have
`kyubi-ctl peer verify` as the other user, one asking from the members
view, one accepting the peer's request in the panel
([testing-and-automation.md](testing-and-automation.md), E2EE
scenarios).

*Built, 2026-12-17: verifying this device from the window.* A login on
an account that already has a cross-signing identity leaves the new
device unverified, and it reads no older encrypted message until the key
backup is open to it. Two ways lead on, and after either the SDK
receives the secrets and reads the backup:

- **Another device.** `verification::VerifyDevice` (`v` in the
  verification panel) sends `RequestOwnVerification`. The actor asks the
  account's other devices through its own identity
  (`UserIdentity::request_verification`, by to-device message), and the
  flow runs as any other. While a verification between the account's
  devices is going, whoever asked for it, another request is refused
  (`CryptoError::AlreadyVerifying`), because the SDK would cancel both;
  the same holds for two requests to one other user. An account with no
  other device is answered with `CryptoError::NoOtherDevice`, and the
  panel points to the recovery key.
- **The recovery key.** `verification::EnterRecoveryKey`, as above.

While the browsed account's device is unverified, the navigator shows a
banner whose button opens the panel, and the account's row in the
account manager has the same button. Each action the panel offers also
has a button there. The flows still advance on the user's command alone.
The T1a test `a_second_device_verified_by_the_first_reads_old_messages`
verifies a second device by SAS and reads a message sent before it
existed.

*Built, 2026-12-02 (M5): verifying another user.* `RequestVerification`
fetches the user's identity from the account's homeserver
(`request_user_identity`) and calls
`UserIdentity::request_verification`, which sends the request in a DM
room. The answer is the new `FlowKey`, and the commands above drive the
flow. `IdentityStatus` reads the account's stored view of the user's
identity (`is_verified`), and sends nothing. Since 2026-12-07 (M6) the
first has a twin that takes the user as the actor's interned key, as a
members view names them: `RequestMemberVerification`. The actor finds
the user ID in its own interner, so the ID never reaches the UI, and a
key it did not make is answered with `CryptoError::UnknownUser` and
sends nothing. The route is the DM because spec v1.19 says that
verifying between two different users "should be performed using in-room
messages" (Key verification framework). The SDK would also complete a
to-device SAS between two users' devices: nothing in matrix-sdk-crypto
0.20.0 restricts a to-device request to the own user
(`receive_any_event`, `verification/machine.rs`), and nothing in the
identity marking below depends on the transport
*[source-read, not tested]*.

Whether the account has verified a person is told in the person panel
(D440, D497), which reads it again at each change of an identity. Since
the stored identity turns verified only once a later key query brings
the signature back (below), it may say "not verified" for a moment after
a verification ends. Until 2026-12-23 a members view said it too.

How the identities end verified, in matrix-sdk-crypto 0.20.0 *[source]*:
each side adds its own master key to the SAS MAC when its own identity
is verified (`get_mac_content`, `verification/sas/helpers.rs` L298–308).
The receiver checks that MAC against the other user's master key in its
store (`receive_mac_event`, L231–242). The identity must already be in
the store when the SAS starts (`get_identities`, `verification/mod.rs`
L140–157). On success `mark_as_done` signs the other user's master key
with the user-signing key (`sign_user`, `verification/mod.rs` L548–575)
and the SDK uploads that signature. `is_verified()` holds when the own
identity is verified and its user-signing key has signed the other
user's master key (`identities/user.rs` L814–836). `sign_user` does not
change the stored identity, so the stored view turns verified only once
a later key query returns the signature. Against tuwunel v2.1.0 this
happened within a second of the SAS ending, without a query from kyubi.

While an in-room flow runs, the actor subscribes to its DM room
(`RoomListService::set_room_subscriptions`) and drops the subscription
when the flow's watcher ends. The room list carries each room's latest
event only (`timeline_limit` 1, matrix-sdk-ui 0.20
`DEFAULT_LIST_TIMELINE_LIMIT`). The SDK hands a verification event to
its verification machine only when that event arrives, decrypted, in a
sync response (`response_processors/verification.rs`, `e2ee/decrypt.rs`
L53). A late decryption does not count. Without the subscription, one of
two T1a runs stalled after kyubi confirmed, and the peer's SAS never
finished (observed 2026-12-02). The likely cause is that kyubi missed
the peer's MAC, which the peer sends immediately before its done
*[inferred]*. With the subscription, every run passed. A room
subscription carries up to 20 events. Two gaps that were behind such
stalls are closed since 2026-12-23 ([D394][dr]): after each step of the
flow the actor makes one short sync request, which sends the replies the
SDK holds back (`AccountSync::send_replies`), and when a key opens a
verification message that is already there, a request included, one that
reads the room again from that message on ([D395][dr],
`account/late.rs`). A request that a room subscription delivers again
maps to the flow already held.

A request from another user is lost when kyubi cannot decrypt it as its
sync brings it, for the reason above
([Q247](open-questions.md#waiting-on-upstream)). That happens when the
request is the user's first event in the room: it comes with a new room
key, sent to-device, and the room list brought the event before the
encryption sync brought the key in a traced CI run (2026-12-12). It also
happens under `cross-signed-or-legacy` when kyubi holds nothing about
the sending device *[source]*. And the verification machine ignores a
request whose sending device it cannot load (`receive_any_event`,
`verification/machine.rs`) *[source]*. Only a later sync response that
carries the event again, such as the first response of a new room
subscription when the room is opened, gives the SDK another look
*[inferred]*. So a user who asks before ever writing in the DM, or from
a device new to kyubi, may never be shown the request. The T1a test
`a_peer_user_asks_kyubi_to_verify_in_the_room_they_share` therefore has
the two exchange a message before the peer asks.

The T1a test
`sas_verification_between_two_users_verifies_both_identities` runs in a
DM room that the two users already share, because of two findings
([Q124](open-questions.md#waiting-on-upstream)). First, a request sent
into a new DM before the other user joins never reached a matrix-sdk
peer against tuwunel v2.1.0. Second, right after kyubi joins a DM, the
SDK does not yet count it as one, so a request then would open a second
DM. The owner decided on 2026-12-02 that kyubi waits ([D47][dr]): when
no DM exists, it creates one, shows that it is waiting for the other
user to join, and sends the request once they have joined and `m.direct`
has come back with a sync. Not built yet: when the wait ends and what a
cancel undoes wait on a core specification (TODO.md), and until then the
actor refuses a request when the SDK finds no direct room with the user
(`Client::get_dm_room`), so no room is made and nothing is sent
(2026-12-13). The 30 seconds that a step often took were kyubi's own
replies waiting in the SDK
([Q125](open-questions.md#settled-by-a-test-or-prototype)); D394 sends
them at once.

The actor cannot tell whether the other user is another local account.
So nothing yet enforces the rule against interactive verification
between kyubi's own accounts
([below](#cross-verifying-own-accounts-optional-off)). That check is a
`kyubi-core` decision over the account list, marked in the actor
(TODO.md). It is specified and proved since 2026-12-12, and not asked
yet ([verification.md §25](verification.md#25-verification-actions),
KV-13 to KV-16): a request to another of the user's accounts gets no
permit, a flow with one takes `Cancel` alone, and every user but the
account's own is refused while the list of accounts cannot be read.
Which accounts the list holds is [Q258](open-questions.md#for-the-user),
and what kyubi does with a request from one is
[Q259](open-questions.md#for-the-user).

### The second check

*Built, 2027-01-02, as a comparison that holds nothing back*
([D1414 to D1417][dr], [the plan](plans/trust-check.md), components 238
and 239 of [verification.md](verification.md#238-the-own-master-key)).
matrix-sdk reads and writes an account's keys through `TrustStore`
(`account/trust/store.rs`), which hands everything on to the SDK's own
SQLite store. On the way it notes how the private master key came: made
here, opened with the recovery key, found at the first look, or sent by
another device. That goes into the same database as one sealed value, a
record with the account's own master key, the backup key that the
recovery key opened, what the homeserver said of a backup that the
master key signed, and who was verified under which key. A record that
can't be read is left as it is and read again later, and no answer is
given without one. One that can't be written stays in memory and is
written with the next change. A private key that arrived while there was
no record counts as sent, never as found.

The actor adds what no store sees: what the user's recovery key opens,
read from the account data of the last sync before matrix-sdk uses the
key, and once more after that where it opened nothing, and a comparison
of emoji that has ended well. `watch.rs` looks 5 seconds after something
changed, checks the signatures itself with `aws-lc-rs`, asks the core,
and compares with matrix-sdk's answer: for the own identity, for a
person and each of their devices, for the backup, and for who sent a
room key. What differs then and again 30 seconds later is logged once in
a run as `account.trust_differs`, with what it is about and the core's
reason. The look at the key backup comes up to a minute later still,
since it may ask the homeserver, once for each backup.

One thing holds already: the yes to the emoji. The panel gives back the
numbers of the emoji it drew, which stay the first that the flow showed,
and the actor confirms only the comparison that has those (KV-26). Any
other is cancelled (`account.emoji_changed`), and the panel says so.

### When somebody's identity changes

**Status: proposed ([D870][dr] to [D873][dr]), built 2026-12-25.** A
person's identity is their cross-signing master key. It changes when
they reset it, and it also changes when somebody who controls their
account or their homeserver puts another key in its place. Nobody but
the person can tell the two apart, so kyubi says that it changed and
lets the user decide.

**What the store knows.** matrix-sdk 0.20.1 remembers ("pins") the first
master key it sees of each person and, apart from it, whether the
account ever verified them *[source]* (`identities/user.rs`). For each
person the account reads:

| Fact | The SDK's | Meaning |
|---|---|---|
| known | `get_user_identity` answers one | the store has an identity of theirs |
| verified | `is_verified` | the account's own identity is verified on this device and has signed this very key |
| verified before | `was_previously_verified` | the account had verified them at some time; stays until it is taken back |
| new key | `identity_needs_user_approval` | they are not verified, and the key is not the one remembered |
| own verified | the own identity's `is_verified` | this device trusts the account's own identity |

**Where a person stands** follows from the five
(`kyubi_core::identity_change`, component 155):

| Standing | When | What it means |
|---|---|---|
| nothing to say | no identity is known; or they are verified; or they never were and the key is the one remembered; or they were, the key is the one remembered, and this device does not trust the account's own identity | nothing changed on their side. In the last case the way on is to verify this device, which brings every verification back |
| reset | not verified, never were, new key | the identity of somebody the user never compared keys with changed |
| broken | not verified, were before, new key | the identity of somebody the user *had* verified changed |
| lapsed | not verified, were before, the key is the one remembered, and this device trusts the account's own identity | nothing changed on their side: the account's own identity was reset, and the signature on theirs went with the old one |

**What a room says.** Over the message field of every timeline and
thread of an *encrypted* room stands one notice, about its joined and
invited members, the account's own user never among them:

- It is about the gravest standing there: broken, else lapsed, else
  reset. The others follow once that is settled.
- A broken one is told one person at a time, since each is a decision of
  its own. Those that lapsed are told together, and so are the resets.
- *Broken* offers to verify the person again, or to go on without.
  *Lapsed* offers the same, with verifying where it is about one person
  alone. *Reset* offers to dismiss it, and says that comparing keys is
  the way to be sure.
- It stays until it is settled, also over a restart, because what it is
  about is in the account's store.

**What is held back.** While a member of an encrypted room is *broken*,
nothing encrypted goes out into that room from this account: messages,
replies, edits, files, stickers, polls and votes, what failed and is
sent again, and the room's own state where that is encrypted
([D1097](architecture.md#decision-records)): its name and topic, the
list of pinned messages, and all of it when it is sent again for
somebody new. The draft stays where it is. With
`security.encryption.send_to = cross-signed-devices`, the default, a
*lapsed* member holds the room back as well: matrix-sdk refuses to
encrypt for either (`has_identity_verification_violation`,
`share_strategy.rs`) *[source]*, and a message that got that far would
stand in the send queue as failed and hold back everything after it.
Under the two other values a lapsed member holds nothing back. What is
not encrypted, such as a reaction, a deletion, or a pin where the room's
state is not encrypted, goes on, and so does everything in a room that
is not encrypted. A room whose encryption is not known yet counts as
encrypted.

**What settles it.** An answer is about the key that was shown: if the
person's key or standing is another one by the time the user answers,
nothing is done and the notice says what is true now.

- *Dismiss* (reset): the new key is the one remembered from here on
  (`UserIdentity::pin`).
- *Go on without* (broken, lapsed): the account no longer counts as
  having verified the person, and the new key is remembered
  (`UserIdentity::withdraw_verification`). A verification that was owed
  is no longer.
- *Block their devices* (reset, broken; [D1301][dr], built 2027-01-02):
  from the next message on no device of theirs gets a room key from this
  account, nor one they add later, whatever
  `security.encryption.send_to` says. It asks first. The block is stored
  before the change is settled as the two answers above do, so somebody
  with a broken identity gets no key in between, and the notice stays
  where it can't be stored. What was said of them may no longer hold by
  then: then nobody is blocked, and the answer says so, as it says when
  only some are. It is not offered for the user's own accounts. The
  block is lifted in the person's profile.
- *Verify again* (broken, lapsed): the ordinary verification, after a
  step before it. matrix-sdk sends each step of a verification into the
  direct room like any message, and refuses to encrypt it for exactly
  these people under the default `security.encryption.send_to`
  *[source]* ([Q1160](open-questions.md#for-the-user)). So kyubi first
  writes down, in the account's encrypted store, that the person's
  verification is *owed*, and then takes it back in the SDK. An owed
  verification counts as "verified before", and as "new key" where the
  person was broken, so the notice and the holding back stay as they
  were until the verification is through or the user goes on without,
  over a restart too. Whatever else asks whether the person's identity
  changed has to ask `Identities::owes` beside the SDK: the person
  panel, an invitation, the sharing of older messages (D1300). The same
  is done before the account accepts a verification that such a person
  asks for. Once the person is verified nothing is owed any more, and
  the standing is "nothing to say".

The SDK leaves the old key remembered where somebody is verified without
anything being taken back first, as when the user verified them on
another device. So kyubi has it remember the key of each verified person
the first time it reads them after a start, and again whenever they were
not verified, or had another key, at the last reading. Else a later
reset of the account's own identity would show the person as broken
instead of lapsed, and a homeserver that brought the old key back would
be told as lapsed, "nothing changed on their side", instead of broken.

All three are local, for every room of the account, and are told to
nobody. Another account of the user keeps its own view.

**The account's own identity.** Where this device had trusted the
account's identity and another one took its place, the SDK holds the own
identity as "verification violation" (`OwnUserIdentityVerifiedState`)
until this device verifies the new one or the user takes note. An
identity reset that this kyubi carries out signs this device with the
new keys, so it raises nothing. Everything else does: a reset from
another device or client, or one by somebody else. So does a reset of
kyubi's own whose answer was lost
([Resetting the identity](#resetting-the-identity)), where the new keys
are nobody's. The alert therefore says what holds in all of these: that
the identity was replaced and that this device does not have the new
one. While a reset runs in this kyubi, no alert is raised. It is shown
on the account's marker, in the navigator's banner, in the status line
as it happens, and in the verification panel, with the ways on: verify
this device, look at the account's devices, or take note of it ("It was
me"), after which the device is an unverified one like any other.

**Which strategy.** `all-devices` does not make the SDK refuse a broken
identity, so under it the account's own check is the only one. It is
made when the user sends. A message that waits in the send queue, as
while the network is down, was checked then and is not checked again;
under the other two values the SDK checks, or leaves the person out, as
it goes out. While a verification is owed the SDK has nothing to refuse,
so a message that was queued before is then in the same place as under
`all-devices`.

**Not covered.** A change that happened before this device first saw the
person cannot be noticed. Inviting a broken person with history shared
([MSC4268](#route-1-msc4268-history-sharing-on-invite)) is not held back
by this rule. With `security.encryption.send_to = verified-devices` the
SDK sends nothing to anybody who is not verified, the steps of a
verification included, so nobody can be verified in an encrypted room
under it. That was so before this rule too. The rest is in
[TODO.md](../TODO.md), "What the warning about changed identities leaves
out".

**Whose identities are read.** At a start everybody's whom the SDK
follows, then each that it says is new or changed. It says nothing of an
identity it had stored before it followed the person, so the members of
an encrypted room are read too, as the room is opened and as something
is sent there. While somebody's changed identity could hold a message
back, the account first asks for a member list it does not have yet, as
the SDK would before it encrypts, and waits five seconds for it. A
message that waited longer is refused, and the request goes on for the
next one.

**In the code.** `kyubi_matrix::account::identities` follows the SDK's
identities for each account: its task reads the facts, asks the core,
tells the rooms that are open (`AccountEvent::IdentityNotice`) and the
account (`AccountEvent::OwnIdentity`), and carries out the answers
(`Command::Identities`). `account/read_only.rs`'s check, which every
send passes, asks it whether a room is held back
(`HeldBack::IdentityBroken`, `VerificationLapsed`; `IdentityUnread`
where the store could not be read, which holds back too).
`account/state_writes.rs` asks the same right before a state leaves
encrypted. The owed verifications are one sealed value in the account's
store. The log says `account.identity_notice`,
`account.identity_settled`, `account.identity_unread` and
`account.own_identity`, without names. The bar is `kyubi_ui`'s
`workspace/identity_notice.rs`
([its keys](ui-and-keyboard.md#timelineevent)), the alert is in the
[verification panel](ui-and-keyboard.md#verification-panel). The tests
with real identities on a mock homeserver are in `identities_tests.rs`,
and `a_verified_users_reset_holds_back_until_they_are_verified_again` in
`kyubi-e2e` goes through a reset and a new verification with a real one.

### Dehydrated devices

**Status: proposed, default off.** A dehydrated device (MSC3814, still a
work in progress) is a virtual device that the homeserver keeps so that
senders can share keys while no real device is online
([dehydrated_devices.rs module docs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/dehydrated_devices.rs#L15)
*[source]*). The account-scope setting
`security.encryption.dehydrated_device` turns it on where
`dehydrated_devices().is_supported()` is true and recovery is set up.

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
| `security.encryption.send_to` | `verified-devices`, `cross-signed-devices`, `all-devices` | `cross-signed-devices` | `OnlyTrustedDevices`, `IdentityBasedStrategy`, `AllDevices` |
| `security.encryption.receive_from` | `cross-signed`, `cross-signed-or-legacy`, `any-device` | `any-device` ([D135][dr]) | `CrossSigned`, `CrossSignedOrLegacy`, `Untrusted` |

Values are listed in their safety order, safest first. Both settings are
`tighten-only` across scopes: a narrower scope may only move them toward
the safe end ([configuration.md](configuration.md)). The default of
`security.encryption.send_to` is the MSC4153 recommendation; that of
`security.encryption.receive_from` is not since [D135][dr] (2026-12-21):
the owner asked that a message from a device its owner has not signed be
shown, with the SDK's red shield at its right edge
([Shields](#shields)), rather than hidden. *Built (2026-12-21):* both
settings are registered and passed to the builder.
`security.encryption.receive_from` also decides which pooled results the
account shows
([Strict trust for pooled results](#strict-trust-for-pooled-results-q10)),
and the settings editor says so beside it. Mapping a value to its SDK
type is boundary conversion in `kyubi-matrix`.

Under every value of `security.encryption.send_to` a device the user
blocked in its owner's [profile view](ui-and-keyboard.md#profile) gets
no key ([D444][dr], built 2026-12-23): not with a message, not when it
asks for one, and not with a room's shared history. Upstream's
`IdentityBasedStrategy` does not look at the block, so kyubi builds with
a patched copy of matrix-sdk-crypto
([dependencies.md](dependencies.md#matrix-sdk-crypto-a-patched-copy)).

### Shields

**Status: decided ([D135][dr]) for the non-strict shield; strict mode
proposed.** Each encrypted timeline item gets its shield from
`EventTimelineItem::get_shield(strict)`, which returns
`TimelineEventShieldState::{Red, Grey, None}` with a
`TimelineEventShieldStateCode` *[source]*
([matrix-sdk-ui event_item/mod.rs L444, L930–980](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-ui-0.20.0/crates/matrix-sdk-ui/src/timeline/event_item/mod.rs#L444)).
The `strict` flag comes from the account-scope setting
`security.encryption.strict_shields` (default `false`). In strict mode,
a key from an insecure source shows red instead of grey *[source]*
(`to_shield_state_strict` and `to_shield_state_lax` in
[matrix-sdk-common deserialized_responses.rs](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-common/src/deserialized_responses.rs)).
kyubi never hides or downgrades an SDK shield. Its own badges sit beside
the shield and never replace it
([What a pooled row shows](#what-a-pooled-row-shows)).

*Built (2026-12-21, [D135][dr]), non-strict only.* `kyubi-matrix` reads
`get_shield(false)` into `RowSource::shield` (`rows::Shield`, red or
grey with the code's name), and a timeline or thread panel's row head
draws it, since [D703][dr] at the row's right edge (`kyubi-ui`'s
`workspace/trust_mark.rs` and `workspace/row_notes.rs`): a
shield-warning icon, red in the theme's danger colour or grey in the
muted text colour, with words for the code in its tooltip and in a
`Status` node `kyubi.panel.<view>.<p>.row.<k>.shield` whose label is
"warning: " and the words; the row's own label ends with them too, in
every panel (`row_frame`). A row the key pool shows from another
account's keys has no source of its own and no SDK shield (matrix-sdk-ui
gives an undecryptable item none); its shield is the decrypting
account's view, `to_shield_state_lax` of the verification state that
account's client reported, carried in `RowPool::Shown::shield`. View
source names the shield and its code.
`security.encryption.strict_shields` is not registered, so the strict
reading is not built, and the automation snapshot's row does not carry
the shield yet (TODO.md).

*Built (2026-12-21, [D135][dr]): why a row is undecryptable.* A row the
account's own client cannot decrypt says why instead of "Unable to
decrypt this message", in the timeline, thread and event panels and the
pinned-events list (`kyubi-ui` `row_actions::undecryptable_text`): from
the timeline item's `UtdCause` (`rows::Utd`), or, where the key pool's
own read of the row answered `SenderIdentityNotTrusted` and the cause
still says the key is missing, as refused by
`security.encryption.receive_from`. A refusal names the setting, so
under `cross-signed-or-legacy` or `cross-signed` a message hidden for
its sender's trust reads apart from one whose key has not come.

## Sharing room keys between own accounts

**The reading.** [architecture.md](architecture.md#requirements) reads
R4's "sharing session keys" as making Megolm room keys that one of the
user's local accounts holds usable by another local account. The user
confirmed that reading on 2026-11-29
([Q1](open-questions.md#for-the-user)), and on 2026-12-02 chose how:
another account's keys are used to decrypt locally and are never copied
([D46][dr]).

**Status: decided ([D46][dr]); Route 1 is proposed ([D12][dr], kept by
D46).** Two routes make one local account's keys useful to another.
Route 1 is MSC4268 history sharing when one account invites the other.
Route 2 is the **local key pool**: an event one account cannot decrypt
is decrypted by another account of the same profile, inside that
account's own client. Keys never move between own accounts over Matrix,
except in MSC4268's own invite flow, and are never copied from one
crypto store into another.

### Why another account's key decrypts

A Megolm inbound session is bound to a room ID and to the creator's
claimed Curve25519 and Ed25519 keys, not to the recipient's user ID.
Account A can decrypt any event of a room for which it holds the
session, whichever account fetched the event
([research/matrix-sdk.md §10](research/matrix-sdk.md)). The pool does
not make events visible. It only makes readable the events that B's
homeserver has already given B, so history visibility still decides what
B sees.

### Route 1: MSC4268 history sharing on invite

**Status: proposed ([D12][dr], kept by [D46][dr]; the SDK default).**
MSC4268 has been in the spec since v1.19 ("Sharing keys between users",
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
`EventTimelineItem::forwarder()`, and the row
[says who it was](#what-a-message-read-with-a-shared-key-says). They are
B's own keys from then on, so they enter B's store and, like any key B
receives, B's backup. This is the one route by which room keys reach
another account, and it goes over Matrix as the protocol defines it
([D46][dr]).

The limits follow from that code: sharing happens only at invite time,
covers only `shared_history` sessions, needs a cross-signed inviter, and
must be accepted within a day. Rooms both accounts already share are the
key pool's. Somebody else who is already in the room gets a
[share of its own](#sharing-history-with-somebody-already-in-the-room).

**Order of the share and the invite.** `invite_user_by_id` runs
`share_room_history(..).await?` first and sends the invite request only
after it returns
([room/mod.rs L2140–2148](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L2140)
*[source]*). Two consequences follow:

- A share that fails with an error aborts the invite: no invite is sent.
  What kyubi then does is [below](#when-the-history-share-fails-q70).
- The to-device message (step 6, `send_to_device` at
  [shared_room_history.rs L127](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/shared_room_history.rs#L127)
  *[source]*) is sent before the invite. If the invite request then
  fails, B's devices have received a bundle from A with no invite in the
  room's state.

An invite from A to B is a public act. It joins the two user IDs in the
room's state for every member and every participating server to see.
When A invites another local account, of whichever profile, kyubi asks
first in a question that names both accounts ([D821][dr]): in the invite
dialog, for `/invite` even with `--yes`, and before a new direct chat
with one, wherever it starts. The to-device bundle message is visible as
metadata to both homeservers, as are the key query and one-time-key
claim for B's devices that precede it. When the invite succeeds, they
add nothing to what the invite already shows. When the invite fails
after the share, these requests are the only link, and only the two
homeservers see it.

**Egress review ([D16][dr]).** Step 6's key query and one-time-key claim
for B, the bundle upload (step 5) and the to-device message are egress
paths that link two local accounts. They are listed in the
[egress inventory](privacy-and-security.md#egress-inventory) (rows 31 to
36), with what each homeserver learns, and must pass the
[egress review](privacy-and-security.md#third-party-egress-review).
Whether they may leave, and by which route, is `kyubi-core`'s egress
decision under the sending account's network policy. All four go to A's
own homeserver, which reaches B's homeserver over federation for the key
query, the claim and the to-device message *[inferred]*.

#### When the history share fails (Q70)

**Status: decided ([D46][dr], the owner's answer to
[Q70](open-questions.md#for-the-user), 2026-12-02); the mechanism is
proposed.** When the share fails and the invite is aborted, kyubi shows
the failure in the inviting account's context, with its cause, and two
actions. It does nothing until the user picks one.

- **Retry** (`invite::RetryWithHistory`, proposed name) calls
  `invite_user_by_id` again, which runs the share and then the invite.
- **Invite without history** (`invite::SendWithoutHistory`, proposed
  name) sends the invite with no share. The dialog says that the invitee
  may be unable to read the room's earlier encrypted messages. "May",
  because a share that failed after step 6 has already delivered a
  bundle, which B can still accept within a day of joining.

Both are named actions with key bindings and palette entries
([D25][dr]).

With share-on-invite fixed on, `invite_user_by_id` cannot invite without
sharing: it tests `self.client.inner.enable_share_history_on_invite` and
shares whenever it is set
([room/mod.rs L2140–2155](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L2140)
*[source]*). The flag is a `pub(crate)` field of the `Client` with no
setter, fixed when the builder runs
([client/mod.rs L420](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs#L420),
[builder/mod.rs L580](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/builder/mod.rs#L580)
*[source]*). The only way in matrix-sdk 0.20 is therefore to send the
raw invite request, as `invite_user_by_id` itself does after the share
*[source]*:

```rust
// kyubi-matrix (planned): the invite request alone, without share_room_history.
let recipient = InvitationRecipient::UserId(InviteUserId::new(user_id.to_owned()));
let request = invite_user::v3::Request::new(room.room_id().to_owned(), recipient);
client.send(request).await?;    // Client::send, client/mod.rs L2371
room.mark_members_missing();    // matrix-sdk-base room/members.rs L68, through Room's Deref (room/mod.rs L222)
```

The request is the same `/invite` that `invite_user_by_id` sends, so it
is part of the account's ordinary homeserver traffic (inventory row 1)
and needs no new row. The raw request is sent from one function in
`kyubi-matrix` (proposed: `kyubi_matrix::room::invite_without_history`),
reached only from the action above.

*Built, 2026-12-02 (M5).* Which invites are pending and what each
command sends are decided by the verified `kyubi_core::invite`
([verification.md, 24](verification.md#24-pending-invites)). The actor
keeps its `PendingInvites`, turns `Invite`, `RetryInvite` and
`InviteWithoutHistory` into the core's inputs, with the room and the
user as their interned keys, and carries out the answer. A `Send` with
the share is `invite_user_by_id`; one without it, which only
`InviteWithoutHistory` for a failed invite gets, is
`room::invite_without_history`. The send's outcome goes back to the core
under the invite's key, also when the room or the user is no longer
known, so a failed send is always reported as
`AccountEvent::InviteFailed` and kept. An invite gets its key when the
user asks for it. A reason ([D463][dr], since 2026-12-23) is kept with
that key for the retries. `invite_user_by_id` takes none, so after a
send with the share the actor sends `room::invite_without_history` with
the reason, which replaces the invitation; where that fails, the person
is invited and the answer is `CryptoError::ReasonNotSent`, which offers
no retry. A retry or an invite without history for a key that names no
failed invite is answered with `CryptoError::UnknownInvite` and sends
nothing.

*Built, 2026-12-13 (M6): the invite dialog and the failed-invite notice*
(`kyubi_ui::workspace`'s `invites.rs`). `space i u` (`invite::Open`) in
a timeline opens the invite dialog for its room, through the panel's
account, with a field for the user ID that publishes no value to the
accessibility tree; the snapshot gives its length only. `enter`
(`invite_dialog::Send`) has the core's parser read the text
(`Invitee::parse`: `kyubi_core::ids::UserId::parse`, then ruma's); text
it refuses sends nothing. Otherwise the account's actor gets `Invite`,
and `escape` (`invite_dialog::Cancel`) closes the dialog. Since
2026-12-23 the field also takes a name: the dialog suggests people from
the account's direct chats, read from its store alone, and opens by
mouse too ([D498][dr]). A failed invite, reported by the command's
answer or by `AccountEvent::InviteFailed`, shows in every timeline panel
of its (account, room) as a notice (`Alert`,
`kyubi.panel.timeline.<p>.invite_failed.<k>`) that says the share or the
invite failed, without saying which or naming the user, and offers the
two choices: `space i r` (`invite::RetryWithHistory`) and `space i w`
(`invite::SendWithoutHistory`), whose text says the invitee may be
unable to read the room's earlier encrypted messages. Each takes the
invite's key (`{"invite": k}`); without one it acts on the panel's
notice when there is exactly one and refuses otherwise, so the view
never chooses among several. A choice is not sent again while its first
send is out. The notice goes when its invite is sent or the actor
answers `UnknownInvite`; it stays, ready for the next choice, when the
invite fails again. The snapshot's timeline carries `invite` and
`failed_invites` (`invite:<k>`; automation protocol 20). Not built: the
sentence that names another local account as the invitee (above), which
needs an own-account answer for invites that no core function gives yet
([TODO.md](../TODO.md), Encryption in the UI).

### The local key pool

**Status: decided ([D46][dr]); the mechanism is proposed.** This is
Route 2. Within one profile ([D37][dr]), when an account's timeline
holds an event it cannot decrypt, kyubi asks the profile's other
accounts to decrypt it, each in its own client, and shows the result in
the requesting account's timeline. No key is copied, nothing pooled is
written to the requesting account's store, and the pool sends nothing of
its own; the requesting account's own read of a row can queue that
account's own key request
([below](#the-requesters-own-read-and-its-key-request)). Every decision
named here is a function of the verified **key-pool policy** in
`kyubi-core` ([verification.md, 3](verification.md#3-key-pool-policy));
the shell gathers facts, calls it and carries out its answer
([D15][dr]).

**As built (2026-12-02; the bookkeeping through the core 2026-12-03).**
`kyubi-matrix/src/key_pool.rs` carries the mechanism below, `kyubi-ui`
shows its rows, and T1a and T1b test it
([testing-and-automation.md](testing-and-automation.md#e2ee-scenarios)).
Where the build differs from or adds to the text below:

- **Where the event and the account's own answer come from.** R's
  undecryptable row is reported by the task that forwards each open
  timeline's diffs, an event-focused panel's included, so rows loaded by
  back-pagination are reported too. The raw encrypted event is the
  timeline item's `original_json()`, which for an undecryptable item is
  the encrypted event, in an event-focused timeline as in the room's
  own. R's own client's answer for the row is read with
  `Room::decrypt_event` in R's own client under an `OwnReadPermit`
  (KS-45, [D114][dr]), only while the pool is on for R's profile,
  another account of that profile is registered and R's room-key stream
  is live; at a sight with no permit the reason is the one R's event
  cache stored (`RoomEventCache::find_event`), or none when the cache
  does not hold the row as undecryptable. A row of another algorithm
  than Megolm is not pooled.
- **The members.** The pool lists every account the registry holds when
  the window starts and every account added since, each with its profile
  and `order`. Each entry is the core's `PoolMember::new` of what the
  pool knows of the account's actor (KS-36), which is the `state()` of
  the core's `ActorRecord` for the account (KS-39): `Running` while it
  runs, `TokenRejected` once the server has rejected its access token
  (soft or hard), and `Stopped` when no actor runs. The pool feeds the
  record's `step` a `SeatTaken` when the actor takes its seat, a
  `TokenRejected` for every rejected token, seat or no seat, and a
  `Stopped` when the actor stops, and does what the step orders. Only a
  `Running` account is signed in, so an account whose token was rejected
  stops being a candidate at once: the actor's session task tells the
  pool, which drops the results that account decrypted and asks for
  those rows again. It is still a requester, since its panels stay
  readable. Only a stop clears the mark. The actor stops sync, then its
  session task, then its other tasks, the seat's asker among them, and
  waits for each before it tells the pool it stopped, so a rejection
  reported while it stops is not carried to its next actor and no row of
  its own reaches the pool afterwards. The pool then keeps the rows
  `rows_kept_at_stop` names, which are every other requester's (KS-40).
  `security.key_pool.enabled` is the core's `pool_enabled` of what the
  window last read for the profile (KS-34): a failed read, and a profile
  the window has not told the pool about yet, are off.
  `security.encryption.receive_from` is fixed when the client is built
  (`ClientSpec::receive_from`) and the pool keeps the value each client
  was built with, resolved in each account's own context (registered
  2026-12-12).
- **Asking once and asking again.** The forwarding task reports every
  undecryptable row. The asker takes a row up at its first sight in the
  run with a known answer only, if that answer lacks a key
  (`SeenRows::sight`, KS-30); a sight with no answer decides nothing. A
  row taken keeps an `OwnRecord` (KS-44): it is asked of no candidate
  until R's own client is read again after the take and still lacks the
  key. Whenever R receives keys, its stream lags, subscribes or ends, or
  the read's permit can be had again after none, R's own client is read
  again about its rows (`reread_targets`, KS-43); a refusal or a
  decryption read then drops the pooled result and ends the asking, and
  a read begun before the key is not kept. A row waits exactly while R's
  own client is known to lack its key and the pool shows no result for
  it (`row_pending`, KS-33). The forwarding task tells the pool when R's
  own client shows a row decrypted or redacted, and the row neither
  waits nor keeps a result from then on (`row_standing`), and an action
  on it asks nothing (`row_provenance`). Beside the room-key stream
  (`retry_targets`), a candidate that starts, and a candidate whose
  room-key stream lagged, is asked for the rows `retry_all` names for it
  (KS-31). Every read of `security.key_pool.enabled` goes through
  `pool_switch` with the profile's last read (KS-38); when the pool
  turns on, the waiting rows `turned_on_targets` names, those of the
  profile's accounts, are asked again of all their candidates. One ask
  of a row is the core's `RowAsk` (KS-37): `begin` fixes the candidates
  it goes through, in KS-19's order, narrowed to the account that
  received keys, started or lagged when there is one, and before each
  `next`, given what the row holds then, names the next or ends the ask.
  So a hidden result goes on to the next candidate, and a shown one, or
  the account's own decryption, ends the ask. What a candidate gave is
  recorded and the next step taken under one lock. A result, shown or
  hidden, is kept exactly while its decrypter is a candidate for the
  requester and R's own client is known to lack the row's key
  (`keeps_result`, KS-32), asked whenever an account stops, a token is
  rejected or the setting changes; otherwise it is dropped with its
  plaintext and the row is asked again.
- **The selection** rests only on rows the core's `selectable` takes
  (KS-35): messages, the pool's included, rows that show as
  undecryptable, the rows a feature module's renderer or the generic
  fallback draws ([D55](architecture.md#decision-records)), and changes
  of the room (D1030).
- **The confirmation** is `timeline::Reply`, `timeline::Quote` and
  `timeline::React` on the selected row, answered with
  `pooled_row::Continue`, `pooled_row::OpenInDecrypter` (the room in the
  decrypting account's context, beside the panel) or
  `pooled_row::Cancel`. The actor asks the core again and refuses an
  unconfirmed reply or reaction that needs it. The same confirmation
  comes before `pins::Pin`, `pins::Unpin` and a report of the selected
  row or of its sender ([D56](architecture.md#decision-records), built
  2026-12-04), and the actor refuses each unconfirmed one too.
- **What is not built.** The shield of a pooled row as the decrypting
  account's view (the timeline draws the row's own shield since D135).

#### Which accounts are asked

The requesting account R holds an undecryptable row in room X, with the
event's session ID and claimed sender. Only a row that R could not
decrypt for want of a key is eligible: `UnableToDecryptReason`
`MissingMegolmSession` or `UnknownMegolmMessageIndex` (matrix-sdk-common
`deserialized_responses.rs` L1202, L1210 *[source]*). A row R refused
itself, above all `SenderIdentityNotTrusted`, is never pooled, so
another account's laxer view of the sender cannot override R's refusal;
nor are malformed events or other decryption failures. Eligibility is
the key-pool policy's answer (proposed). The **candidates** are exactly
the other accounts of R's profile that are signed in and unlocked, never
R itself, and none at all when R's profile resolves
`security.key_pool.enabled` to `false`. They are tried in a fixed order:
the registry's `order`, then the `acct-id`. Paused (`enabled: false`),
locked and signed-out accounts have no running client, so they are not
candidates
([States](#states)).

The pool coordinator in `kyubi-matrix` (proposed:
`kyubi_matrix::key_pool`) asks the candidates one at a time, through
their actors, so no actor touches another account's `Client`. For a
candidate C it does the following, on C's own client:

1. `client.get_room(X)`
   ([client/mod.rs L1742](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs#L1742)
   *[source]*). If C has no `Room` for X, the attempt fails and the next
   candidate is asked. The candidate set does not change.
2. `room.get_encryption_info(session_id, sender)`
   ([room/mod.rs L2049](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L2049)
   *[source]*). It is a lookup in C's crypto store and returns `Some`
   only when C holds the inbound session for that room and session ID
   (`get_session_encryption_info`, matrix-sdk-crypto `machine/mod.rs`
   L2797 *[source]*). On `None` the next candidate is asked.
3. Only then `room.decrypt_event(&raw, None)`
   ([room/mod.rs L1956](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L1956)
   *[source]*). The raw event comes from R's timeline item,
   `EventTimelineItem::original_json()` (matrix-sdk-ui
   `timeline/event_item/mod.rs` L516 *[source]*), cast to
   `Raw<OriginalSyncRoomEncryptedEvent>` *[inferred]*: the cast is not
   yet checked against ruma 0.18. The push context is `None`, so the
   result carries no push actions.

The first decryption that succeeds and that the policy lets R show
([Strict trust](#strict-trust-for-pooled-results-q10)) is the answer.
The decrypting actor holds a `KeyPoolPermit` that the core issued for
(R, C, X), and its decrypt call takes it by value; the permit, its type
invariant and the clippy entry that confines
`matrix_sdk::Room::decrypt_event` to `kyubi-matrix/src/key_pool.rs`,
where it runs only under a `KeyPoolPermit` or, for the requester's own
client, an `OwnReadPermit` ([D114][dr]), are proposed
([verification.md, 3](verification.md#3-key-pool-policy)).

**Why step 2 comes first.** matrix-sdk's default feature
`automatic-room-key-forwarding` is on in kyubi's build (the workspace
`Cargo.toml` does not turn default features off). With it, a decryption
that fails with `MissingRoomKey` or `UnknownMessageIndex` queues an
`m.room_key_request` from the decrypting account to its own devices
(`decrypt_room_event_inner`, matrix-sdk-crypto `machine/mod.rs`
L2513–2525; `create_outgoing_key_request` in `gossiping/machine.rs`,
which sends only when the account has a verified own device and has not
asked for that session before, L797–810 *[source]*). The request would
leave on C's next sync, at the moment the user reads as R, and its room
and session ID are in clear. Step 2 means `decrypt_event` runs on C only
when C holds the session, which closes the `MissingRoomKey` case. It
cannot close `UnknownMessageIndex`, where C holds the session only from
a later message index, because no public call reports the first known
index. The owner accepted that request on 2026-12-02
([Q121](open-questions.md#for-the-user)): C holds the session, so it was
in the room, and the request is the one its own client sends for that
session the first time a decryption of it fails there (at most one per
session, and only with a verified own device); the pool can only make it
come earlier. The feature stays on. A decryption refused for sender
trust (`SenderIdentityNotTrusted`) queues no request.

#### The requester's own read and its key request

The same rule applies to R. Reading R's own client about a row under an
`OwnReadPermit` ([D114][dr], proposed;
[Q379](open-questions.md#for-the-user), open) is a decryption in R's
client, and one that fails with `MissingRoomKey` or
`UnknownMessageIndex` queues an `m.room_key_request` from R to its own
devices, room and session ID in clear, unless R's client has stored one
for that session already. Where R's decryption of the row at sync made
one, the read sends nothing new. Where it could not, because R had no
verified own device then and has one now, the read queues R's first
request for that session, which leaves at R's next sync. That request is
the one R's own client would send the next time it tried the row
*[inferred]*; the read can make it come earlier.

One change that lets several accounts be read (the pool turned on for
their profiles, a profile mate registered) reads them one account at a
time, on the core's `fan_out_schedule` with gaps of one to five seconds
([Q378](open-questions.md#for-the-user)) counted from one start, so no
two of the requests such reads queue are queued in the same instant
([D11][dr]). One read of the settings turns the pool on or off for every
profile in one change, so the profiles' accounts share that schedule.
Reads that keys or a lag start for one account go at once.

R's request and a candidate's can be queued in the same instant for one
session, rarely: the pool asks the candidates straight after R's read,
and a candidate C that holds the session only from a later message index
queues its own request when its decryption fails (above, Q121). The two
requests leave on R's and C's next sync requests, which each account's
own sync loop sends: matrix-sdk 0.20.0 sends the queued requests
alongside each sliding-sync request and after handling each response
(`sliding_sync/mod.rs` L612–650 and L712–722, read on 2026-12-19). When
they leave is set by those loops, not by when the pool queued them
*[inferred]*. A homeserver that holds both accounts links the two by the
session ID however far apart they leave; an observer of the traffic
alone sees each account's sync requests, whose times the sync loops set.
A stagger between R's read and the ask would hold up the pooled answer
without making the two harder to link for either. None is added; whether
the own read is accepted at all is Q379.

#### What a pooled row shows

- **The shared-key badge.** The row shows the decrypted content with a
  badge: "Decrypted with keys from your account ‹label›", with that
  account's marker. It never looks like R's own decryption. Since D138
  (2026-12-21) the badge is a key icon, in the warning colour, with
  those words in its tooltip; since D703 (2026-12-23) it stands at the
  row's right edge, in the place of the shield, and a row with both
  shows the shield, whose tooltip says both
  ([ui-and-keyboard.md](ui-and-keyboard.md#accessibility)).
- **The shield is the decrypting account's view.** kyubi computes the
  shield from the `EncryptionInfo` of C's result with
  `VerificationState::to_shield_state_strict` or `_lax`
  (matrix-sdk-common `deserialized_responses.rs` L104, L139 *[source]*),
  the conversion the timeline uses, with `strict` from R's
  `security.encryption.strict_shields`. The verification state is C's
  view of the sender: whether C has verified the sender's identity, not
  whether R has. The two views can differ, for example when C once
  verified the sender and R never did. The details view says so, and
  names the decrypting account and the session ID.
- **Held in memory only.** The plaintext lives in R's actor for the
  running session and is never written to R's stores, caches or logs.
  R's event cache keeps the encrypted event. Reopening the timeline
  after a restart asks the pool again.
- **R's own key wins.** When R later obtains the key itself (from a
  room-key event, its backup or MSC4268), the SDK's redecryptor decrypts
  the event in R's own timeline, and the row drops the pooled result and
  its badge.
- **Notifications and counts are R's own.** A pooled result does not
  change R's notifications, unread or highlight counts or mention
  detection, which come from R's own data
  ([Notifications and unread counts](#notifications-and-unread-counts));
  proposed.

#### Strict trust for pooled results (Q10)

`Room::decrypt_event` applies the decrypting client's own
`decryption_settings()`
([room/mod.rs L1962–1969](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L1962)
*[source]*), so the SDK checks C's `security.encryption.receive_from`,
never R's. The SDK's check (`check_sender_trust_requirement`,
[machine/mod.rs L2326–2398](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/machine/mod.rs#L2326)
*[source]*) accepts `Verified` under every requirement,
`UnverifiedIdentity` under all three, and `UnsignedDevice` or `None(..)`
under `CrossSignedOrLegacy` only for a legacy session. The legacy flag
is on the session and is not in `EncryptionInfo`, so R cannot re-run the
SDK's check on C's answer.

kyubi therefore applies R's requirement in the core (proposed). A pooled
result is shown only if C's requirement is at least as strict as R's in
the safety order `cross-signed` ⊑ `cross-signed-or-legacy` ⊑
`any-device` (the SDK's accepted sets nest, so C's check then implies
R's), or the verification state C reports meets R's requirement without
the legacy exception: `Verified` meets every requirement,
`UnverifiedIdentity` meets `cross-signed` and `cross-signed-or-legacy`,
and every other state meets only `any-device`. The check is on the state
C reports, which is C's view of the sender; R's own view may differ, and
kyubi does not recompute it. Otherwise the row stays undecryptable and
says that account ‹label› could decrypt it but this account's trust
setting hides it. The rule is conservative: R may hide a legacy session
that R's own client would have accepted. Whether it behaves this way
against a server is
[Q10](open-questions.md#settled-by-a-test-or-prototype), measured in
M5's pool scenario.

#### Re-decryption when an account receives keys (Q34)

The coordinator subscribes to every running account's
`Encryption::room_keys_received_stream()`
([encryption/mod.rs L1981](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L1981)
*[source]*), which yields each new session's room ID and session ID
(`RoomKeyInfo`, matrix-sdk-crypto `store/types.rs` L498). When account C
receives keys, the core picks the pending undecryptable rows of the
other accounts in C's profile whose room and session match and for which
C is a candidate, and the coordinator asks C for them. A candidate that
becomes available (signed in, unlocked, resumed) or
`security.key_pool.enabled` turning on retries every pending row of its
profile. Whether open timelines update without a reload, and whether
rows loaded by back-pagination are asked, is
[Q34](open-questions.md#settled-by-a-test-or-prototype).

#### When the pool is off, or an account is not available

- `security.key_pool.enabled` resolved to `false` for the profile: no
  account is asked, and rows already shown from the pool revert to
  undecryptable at once, because their plaintext is dropped from memory.
- A decrypting account that is paused, locked, signed out or removed
  leaves the candidate set. Rows it decrypted revert, and the next
  candidate, if any, is asked.
- No candidate holds the session: the row stays undecryptable, as the
  SDK shows it.

#### Acting on a pooled message

**Status: decided ([D46][dr]; asking made a setting by [D80][dr]).**
Replying to, quoting or reacting to a row decrypted by the pool asks for
confirmation unless the room's `key_pool.confirm` is `allow`. The
setting is room-scope, `ask` by default, and a value that cannot be read
asks (the core's rule is KS-41 of
[verification.md](verification.md#3-key-pool-policy), specified
2026-12-12; the shell does not read the setting yet). The dialog names
the risk: the room's members and servers will see account ‹R› respond to
a message it had no visible way to read, which can link the two
accounts. It offers to continue, or to re-open the event in the
decrypting account's context, where the action needs no confirmation
([Choosing send-as](#choosing-send-as)). Both choices are named actions
([D25][dr]). Forwarding a pooled message from R's context was proposed
to ask the same; since 2026-12-22 it is refused instead, under `allow`
too, and the refusal names the way round, which is to forward it from an
account that read it ([D252](architecture.md#decision-records)): the
pool does not say whether the text is a file's name. It gives a
message's formatted body or caption with its text, so the row is drawn
with its formatting and keeps its spoilers hidden (B440). Its links are
refused under `allow` too, and the refusal names the same way round: a
join would tell the sender that this account read what only another
could, and a web page would open by this account's network policy and
not by the other's, which may be Tor.

Deleting a pooled message asks once, not twice: the question every
deletion asks carries the pool's warning as well
([D250](architecture.md#decision-records), built 2026-12-22). Its answer
counts as this confirmation. An edit never meets the pool, since an
account edits only what its own client reads.

A read receipt never asks: an account sends receipts for messages it
cannot read anyway, and receipts follow the focus rules
([No side effects across accounts](#no-side-effects-across-accounts)).
An action on a row R decrypted itself never asks. Whether an action
needs the confirmation is the key-pool policy's answer, which the action
path asks before the send-as check.

#### Backups and their download

Each account's key backup holds only the keys that account received:
room-key events, its own backup, MSC4268 bundles. Pooled decryption
writes nothing to any store, so nothing pooled reaches a backup, and
[Q9](open-questions.md#settled-by-a-test-or-prototype) no longer arises.

`security.encryption.backup_download` picks `EncryptionSettings`'
`backup_download_strategy` when the account's client is built:

- **`once` (default) maps to `BackupDownloadStrategy::OneShot`.** The
  SDK downloads every key in the backup when a new backup key is enabled
  (after recovery, or when a verification delivers the secret), and does
  not repeat it on later starts, which resume from the stored key
  (backups `mod.rs` L870–892 and L934–952 *[source]*). The SDK creates
  no per-message download task under this strategy (`initialize_tasks`,
  [encryption/mod.rs L235–245](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L235)
  *[source]*), so `maybe_download_room_key` does nothing, and a pooled
  `decrypt_event` on C never fetches from C's backup. The SDK's own
  comment warns that the download is unpaginated and "doesn't work for
  any sizeable account", and a failed download is only logged, not
  retried (L874–892 *[source]*). How it behaves with a large backup, and
  how kyubi notices a failure, is
  [Q122](open-questions.md#settled-by-a-test-or-prototype).
- **`once-and-per-message` adds a fallback** for keys another client
  writes to the backup later. Turning it on accepts the timing link D46
  names. The mapping ([D391](architecture.md#decision-records)):
  `OneShot`, plus kyubi's own call to
  `Backups::download_room_key(room, session)` (backups `mod.rs` L503
  *[source]*) for the account's own undecryptable rows only, never for a
  pooled attempt. Under this mapping a pooled attempt still never
  fetches from C's backup, so the link is only R's own fetch at the
  moment it shows the row. The alternative is the SDK's
  `AfterDecryptionFailure`: its download task and UTD handler
  (encryption `mod.rs` L241–245, backups `mod.rs` L781–786) then also
  fire inside `decrypt_event` for C's failed pooled attempts (room
  `mod.rs` L1981–1986), which is the link D46 describes, and the whole
  download is lost, because `download_all_room_keys` is private and runs
  only under `OneShot`; kyubi would replace it with
  `download_room_keys_for_room` (L471) per room. The mapping built keeps
  the link smaller than D46 assumed. *Built, 2026-12-22:*
  `kyubi-matrix`'s `key_pool.rs` (`Fetches`) asks the core at each sight
  of a row (KS-42) and makes the request; the key then reaches the row
  through the account's own store, as one from a sync does. Once the
  backup has answered that it has no key for a session, none of its rows
  asks again for an hour; after that, the next report of any of them
  does ([D773](architecture.md#decision-records), 2026-12-26). When a
  row may be fetched for again is
  [Q308](open-questions.md#for-the-user). Under either value the user
  may ask for one message's key by hand, at any time:
  `timeline::LookForKey`, "Look for the key in the backup" in the
  message's menu. The T1a test
  `a_row_fetches_its_key_from_the_backup_when_the_setting_says_so`
  recovers a device while the server fails the whole download: its rows
  decrypt under `once-and-per-message` and stay undecryptable under
  `once` until the user asks for one's key.

#### Rooms left out of the backup

**Status: decided (D1421), built 2027-01-02.** With
`security.encryption.backup_upload` off for a room, this device uploads
none of the room's keys.

Where it takes effect: the SDK asks the account's store for up to 100
keys at a time (`inbound_group_sessions_for_backup`), encrypts them and
uploads them, until the store has none (`matrix-sdk-crypto` 0.21.0
`backups/mod.rs`, `matrix-sdk` 0.21.0 `encryption/backups/mod.rs`
*[source]*). Kyubi's store stands around the SDK's and answers that
question itself:

1. It reads keys that are not marked as backed up. The SQLite store
   gives them in no order of rooms, and only as many as it is asked for.
2. It asks for the setting of each room among them, every time. The
   account's actor answers, as it does for
   [media](configuration.md#settings-in-matrix-account-data), 64 rooms
   at a time. Where no answer comes for 10 seconds, those left count as
   "unread".
3. The core picks the keys that go, or has it read more
   ([BK-1 to BK-5](verification.md#251-which-room-keys-go-to-the-key-backup)).
4. Where the settings changed while it looked, it begins again, up to
   three times.
5. Where every key stays, it remembers that until a key is saved, the
   state of the backup is reset or the settings change (BK-6), and for
   10 minutes at most: nothing tells it that a room left a space. The
   SDK asks after every sync, and reading thousands of keys that stay
   each time would cost too much. A new key has them read once more:
   with the encrypted SQLite store, 9 ms for 1,000 keys that stay, 86 ms
   for 10,000 and 254 ms for 30,000 (a release build on a cloud machine,
   2027-01-02). A room whose settings could not be read is asked about
   again after every sync.

A room's yes counts only where it is sure (`account/backup_rooms.rs`).
Either the value holds whatever the room is and is in: no condition sets
the key, and no space unless the room or a policy does (`certain` in
`kyubi-settings`). Or everything it depends on is known: the client has
listed every room since it started, the store gave all it was asked for,
and the state of the room and of every joined space has come. Of a room
that was joined a moment ago the SDK knows the membership before a sync
brings the state; the account's own member event, which comes with the
rest, tells the two apart. A room that the client doesn't know, whose
keys were shared before the account joined, is not known either. A no
counts always.

What follows from that:

- **At a login** the SDK makes the backup before the actor runs. Nothing
  goes up then. The next sync asks again.
- **Turning it off** stops what was not sent yet, a batch that had
  failed included (the copy's change in
  [dependencies.md](dependencies.md)). A request under way goes on, and
  matrix-sdk tries it again for up to 15 minutes while the homeserver
  answers with an error (`http_client/native.rs` *[source]*). Keys in
  the backup stay there. Deleting them from the server is possible
  (`DELETE /room_keys/keys/{roomId}`) and is not offered: the homeserver
  may have kept a copy, and other devices would lose the history.
- **Turning it on again** uploads the keys that stayed.
- **A reset of the identity** makes a new backup, and the same rule
  fills it.
- **Key loss.** Before an account is removed, Kyubi checks whether the
  recovery key brings everything back. It doesn't where a key is missing
  from the backup, whether it stays by the user's wish or has not gone
  yet, or where that can't be read (BK-10).

Room info has a line on where the room's keys go from this device
(BK-7): to the key backup, to none, or to none until the settings can be
read. It asks again when the settings or the backup change, and every
minute. Where they stay, it says whether this device knows of earlier
ones in the backup, and that there may be others: from the user's other
clients, or from before the backup was set up anew. It never says that
the keys are nowhere else.

#### Message keys in a file

**Status: built 2027-01-02 (D1422).** What keeps the messages of a room
readable whose keys stay out of the backup is a file. The verification
panel saves the account's keys to one and takes keys from one, and room
info saves those of its room (`account/key_export.rs`).

- **The format** is the one of the Matrix specification ("Key exports"),
  which Element and other clients read and write: the keys as JSON,
  encrypted with AES-CTR under a key that PBKDF2 makes of the passphrase
  in 500,000 rounds, as matrix-sdk 0.21.0 does *[source]*. It uses no
  public-key cryptography, so a quantum computer gains little against
  it. Its weak side is the passphrase, and the form says so.
- **Writing.** The passphrase is typed twice and may not be empty. The
  file is written beside its place, readable by its owner alone, and
  takes its place once it is whole. An older file is replaced only then.
- **Reading.** A file is somebody's input. Before matrix-sdk reads it,
  Kyubi refuses one of more than 256 MiB, and one that asks for more
  than 10 million rounds: matrix-sdk takes the count from the file, and
  nothing can stop the work once it runs. Kyubi takes it from the same
  letters, without what stands on the lines that begin like the first or
  the last one, which matrix-sdk leaves out. Keys the account has
  already are not replaced by worse ones. Keys that are new go to the
  backup if their room's setting says so.
- **Whose keys they are** the file doesn't say, so Kyubi can't refuse
  one of another own account. The form says to take only a file of this
  account. Kyubi itself never moves keys between accounts (D46).

#### Linkability and blast radius

The entries marked *[inferred]* are reasoning from the protocol, not
observations.

| Mechanism | Who could link A and B | Record left behind |
|---|---|---|
| Route 1, MSC4268 invite | Every member and server in the room sees the invite. Both homeservers see a to-device message from A to B's devices, and A's homeserver stores the encrypted bundle. If the invite fails after the share, only the two homeservers see the link. | Invite in room state; the bundle file on A's media repository |
| Route 2, pooled decryption | Nobody through the pool itself, which sends and stores nothing. Two SDK requests can still leave, each a key request from one account to its own devices naming the room and session in clear: the decrypting account's when it holds the session only from a later index, accepted ([Q121](open-questions.md#for-the-user), 2026-12-02); and the requesting account's first request for the session when its own read fails and its client had made none ([D114][dr], proposed; [Q379](open-questions.md#for-the-user), open). Each goes to its own account's homeserver; queued in one instant for one session, they leave at each account's next sync *[inferred]*, and a homeserver that holds both accounts links them by the session ([above](#the-requesters-own-read-and-its-key-request)). With `once-and-per-message`, R's own backup fetch follows R's own undecryptable row. | None |
| Acting on a pooled message | The room's members and servers see R reply to, quote or react to an event R had no visible key for *[inferred]*. Asked each time ([above](#acting-on-a-pooled-message)). | The reply or reaction |
| Cross-verification, manual | A's homeserver receives A's key query for B and stores A's user-signing signature over B's master key. *[inferred]* If B is on another server, the query reaches B's homeserver over federation. | Signatures |
| Cross-verification, interactive | Both homeservers, through a DM room and its verification events. | DM room |
| Route 3 | Both homeservers, through to-device traffic. (Refused by the SDK anyway.) | — |

**Blast radius.** The pool adds none to an account's stores or backups:
compromise of B's store or B's backup exposes only B's own keys, and
handing B's account to someone else hands over nothing of A's. While
kyubi runs, every account's client is in one process, which an attacker
on the machine reaches whether or not the pool is on.

**Tor accounts.** The pool applies whatever the accounts' network
policies, because it sends nothing ([D6][dr] is unaffected). The
separation for accounts the user wants unlinked even on this machine is
the profile: accounts in different profiles never pool ([D37][dr]).
Acting on a pooled message asks the same confirmation for every policy,
as `key_pool.confirm` sets it.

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
and the shared key backup. The pool works for them as for any two
accounts of a profile, and is rarely needed. Own-device key forwarding
stays on ([Q121](open-questions.md#for-the-user), answered 2026-12-02).

### Sharing history with somebody already in the room

**Status: decided ([D1100][dr] to [D1102][dr], the owner's ask of
2026-12-26); how it reaches the SDK is proposed ([D1103][dr]).**

The case that leads the design: a room is open to the members of a space
(`restricted` join rule), encrypted, with `shared` history. Somebody
joins it by themselves. Their homeserver gives them every earlier
message, and they can read none, because MSC4268 shares keys only on an
invitation. Any member who has the keys can now share them.

#### Sharing

`/sharehistory <person>`, *Share older messages* in a person's menu and
profile, and the palette's entry all start the same thing, through the
panel's account. The line that says somebody joined gets it once
timelines show that line ([TODO.md](../TODO.md)):

1. **The core judges the facts it is given**
   (`kyubi_core::history_share`, component 186), and answers with a
   refusal that says why, or with what the question has to mention. It
   is judged again when the user says yes.
2. **The question** names the person and the room, and says that they
   will be able to read what was said there while it was open to new
   members, as far as this computer has the keys. Which messages a key
   opens is not written on it, so the question can't say how far back
   that goes. It names the user ID beside the display name. It adds a
   sentence when some of the person's devices get nothing, because their
   owner has not cross-signed them, when another member has the same
   name or Kyubi could not read the whole member list to check, and when
   the person's identity is another one than Kyubi first saw. `--yes`
   skips the question, but not in the last two cases. A yes counts for
   that person, that room and what the question said: if something else
   has come up when it is judged again, the question is asked again.
3. **The share** downloads the account's backed-up keys of the room if
   that has not been done, collects the sessions marked
   `shared_history`, uploads them as an encrypted file, asks for the
   person's devices, and sends the file's key to each device they have
   cross-signed. The upload can take a while, so after it the core
   judges everything once more, and only then does the file's key go. A
   file that Kyubi itself would refuse, over 32 MiB or 50,000 keys, is
   not uploaded; the list of what is withheld stays out where only that
   makes it too long.
4. **The answer** says to how many of their devices the keys went.

It is refused when the room is not encrypted, its history is closed to
new members (`joined` or `invited`), the person is not in the room or is
an account Kyubi holds, the account or the person has no cross-signing
identity, none of the person's devices is cross-signed, the person's
identity changed after they were verified (also while their new
verification is only owed, D873), or there is no key to share. The
accounts Kyubi holds are those of every profile, also of one that was
not opened since Kyubi started: their user IDs are read from their
stored sessions, and nothing of them starts. While one of them can't be
read, because the keyring is locked, nothing goes to anybody and nothing
is taken, since the person may be that account. Nothing goes to somebody
who is only invited either, and the user is told why. Kyubi does not
invite them again by itself.

What the other side does with it is up to their client. Read on
2026-12-26: matrix-sdk 0.20.1 and Sable's fork of it
(SableClient/sable-next at 3b02ccd) take a bundle only from the person
who invited them and within a day of accepting, and drop it silently
otherwise. The question says that the person needs a client that asks
them, as Kyubi does. In the other direction sable-next sends to somebody
who joined for the first time without an invitation, so Kyubi gets its
offer.

#### Being offered history

The SDK keeps the details of a bundle it does not take, by room and
sender, and tells who listens to `historic_room_key_stream`. Kyubi tells
the core of each. One the SDK takes by itself is left to it, and nothing
is taken from another account Kyubi holds or from somebody ignored.
Every other bundle is remembered, whether or not the account is in the
room yet, such as those that come with an invitation to a space: one of
a person for a room, the newest, at most 128 of one person and 512 in
all. Where they are too many, those the user is done with go first. The
room shows those that may be approved now, at most 4 at a time, and
works that out anew whenever a membership, a device or an identity
changes ([Q1100](open-questions.md#for-the-user)). The offers are kept
with the account's encrypted data, with a digest of the bundle's details
but without the file's address or key, which stay in the SDK's store.

- **The notice** stands over the room's timeline: who offers older
  messages, that the user takes this person's word for who wrote them,
  and whether the two have compared keys, with words of its own for
  somebody whose identity is another one than Kyubi first saw. It has
  *Get the messages* and *Not now*, each with a key. After *Not now* the
  same bundle is not offered again, also after a restart; another one
  from the same person shows again, but after everybody else's, and
  ignoring the person ends them.
- **On approval** the sender's devices and identity are asked for again
  and judged again. If less is known of the person than the notice said,
  nothing is fetched and the notice is shown again. If the person has
  sent another bundle meanwhile, that one is a new offer. Then the file
  is downloaded, up to the limit, and its keys are looked through: only
  the room's, no session said to be from one of the account's own
  devices, and no more than the limit. What is left is imported.
- **A failure** is said in the notice with its reason. One that can pass
  (the network) can be tried again, and newer offers do not push it out;
  a file that is gone, too large or not a bundle ends the offer, and it
  is not made again.
- **Without an offer**, each message from before the account joined says
  that a member who can read it may share its key with `/sharehistory`.

#### Sharing ahead with a space invitation

**Status: built on 2026-12-27 ([D1104][dr] to [D1107][dr], the owner's
asks of 2026-12-26)**, except the entry in the inbox. The rules are
component 189 of
[verification.md](verification.md#189-sharing-a-spaces-history-ahead),
`kyubi_core::history_ahead`. The account's half is
`account/history_share/ahead.rs`, with `own_joins.rs` for what the
account joined itself. How it looks and its keys are in
[ui-and-keyboard.md](ui-and-keyboard.md#sharing-older-messages).

Somebody invited to a space can join its restricted rooms by themselves
and then finds them unreadable. The person who invited them can share
the rooms' history along with the invitation. The invitation goes to the
space, so MSC4268's own share does not cover this.

**The invitation's list.** Inviting somebody to a space says "Also share
the history of 6 rooms", with the rooms in a list to tick. All are
ticked, as Kyubi shares a room's history with every invitation to a
room. A room is in the list when

- the account is in it, and it is encrypted;
- its history is `shared` or `world_readable`;
- its join rule lets in the members of this very space, and the space
  lists it, so that the invitation tells of no room that the space does
  not show;
- the account holds a key that may be shared.

A room that anybody can join is not in it
([Q1340](open-questions.md#for-the-user)).

At most 200 rooms go with one invitation. Where there are more, the list
has the first 200 in the space's order and says how many it leaves out.

**The sending.** The invitation goes first, alone. The rooms follow one
after the other, each through the steps of a share by hand: judged,
collected, uploaded, judged again, and only then sent. The person is
invited to the space and not yet in the room, which is the one fact that
is judged differently. An answer that Kyubi asks too often (429) is
waited out as long as the homeserver says. What is left when Kyubi
closes goes on at the next start, unless the invitation was declined or
taken back meanwhile. The yes on the invitation is for the history as it
is then, so this goes on for seven days at most. A ticked room that has
not gone by then, or that was refused for a reason that waiting does not
cure, counts as one whose messages all came later, and what the
invitation says about those holds. That the invitation still stands is
asked of the notes once more for each device that gets the key. The
status says how many rooms are done; it can be stopped, also before a
room that is tried again. Where only the message with the file's key did
not arrive, the next try sends that alone. After a stop nothing of this
invitation goes by itself any more, not when the person joins either:
with an automatic choice the notice asks instead. Several people invited
at once get the same upload of a room, each with the key in a message of
their own. The homeserver then sees that these people fetch one file,
and it saw them invited together before.

**Size and time.** A file with 5,000 sessions, a tenth of the most a
recipient takes, has 2.5 MB; making it took 4.3 s and taking its keys
3.3 s, in a development build on a shared cloud machine
(`the_size_and_time_of_five_thousand_sessions`, 2026-12-27). A session
lasts for a hundred messages or a week, so that is a room of up to half
a million messages.

**What cannot be taken back.** Keys that went are gone, also if the
person never joins. The dialog says it once, in the line with the count.

#### When messages came after the sharing

Between the sharing and the day the person joins a room, new messages
come with keys that they do not have. The account knows this only from
what it noted itself: who it invited to which space, with which identity
key, for which rooms, and which sessions went. The notes are kept with
the account's encrypted data and are never logged. They end when the
person has every room, leaves the space, or after a year.

The invitation asks what to do then, with the setting
`security.encryption.share_after_join` as its default:

| Choice | What happens when they join a ticked room |
|---|---|
| As soon as they join | Kyubi sends the rest at once. This shows that the account is online |
| With my next message there | Kyubi sends the rest when the user next writes in that room |
| Ask me (default) | The notice below |
| Never | Nothing |

**The notice** stands over the composer of the room: "*name*, whom you
invited to *space*, joined and can't read the messages since *date*.
Share them?", with *Share* and *Not now*, each with a key. It says what
Kyubi knows, that it did not send these keys, and not what the person
can read, since somebody else may have shared them. With nothing sent it
speaks of all older messages. Several people are one notice. *Not now*
holds for this person and room. Whoever joined while Kyubi was closed,
or in a stretch that a sync left out, is asked for at the homeserver, so
that the notice does not wait for the room to be opened. A joining is
judged only with the keys read and the joining of the space known; what
is not known yet settles nothing. The inbox is to have an entry that
leads there (not built, [TODO.md](../TODO.md)). A warning that the
person's identity changed comes first and holds the notice back until it
is settled. With another identity than the one invited it does not come
back ([Q1341](open-questions.md#for-the-user)). *Share* is a share by
hand, question and all if there is something unusual.

**What goes by itself** goes only when all of this holds, and once for a
person and a room:

- the account's own note says that it invited the person to the space,
  that the room was ticked, and which choice was made;
- the person was invited, then joined, and is still in the space;
- the room still lets in the members of that very space, and its history
  is still open;
- the person's identity is the one noted at the invitation.

Any other room of the space gets the notice at most, whatever was
chosen. Where something should go by itself and is refused, nothing is
said ([Q1342](open-questions.md#for-the-user)). A homeserver can make up
that somebody joined, but not whom the user invited, nor that person's
cross-signed devices.

#### Taking what came with a space invitation

A bundle is taken without a question when it came from the person whose
invitation to a space the account accepted, for a room that lets in the
members of that space, which this device joined less than a day ago by
its own clock, without an invitation to the room itself, from a device
its owner has cross-signed, with the identity they had when the
invitation was accepted. This is what the SDK does with a bundle that
comes with an invitation to a room. Every message still says who shared
its key. Nothing is fetched before the user opens the room, so that a
bundle which comes later does not tell its sender that the account is
online. One that comes while the room is open is taken by itself within
an hour of the joining, which has just told as much; after that it waits
until the user opens the room again, or takes it by hand. While the user
isn't in the room, open or not, it shows no notice about such a bundle:
it would ask about something that is taken as soon as they are back.
Everything else stays an offer.

#### What a message read with a shared key says

`EncryptionInfo::forwarder` names who shared the key. The row's grey
shield says "*name* shared the key to this message; Kyubi cannot tell
whether *sender* wrote it", on the timeline, in threads and wherever a
row's shield is shown. An own message says "*name* shared the key to
this message, which says it is from *sender*". This holds for a share on
an invitation as well.

*Built on 2026-12-26.* `RowSource::shared` names the person, and the
core's `row_says` gives the shield and the words (HX-18). A row's
tooltip gives the person's user ID beside the name; the row's label, the
status line and the source panel give the name alone (D92). Another
reason of the shield is said too. If the sender shared the key, the row
says that Kyubi cannot tell which device wrote the message. A row that
the key pool shows says only that somebody shared the key.

### History visibility and shared_history

The spec defines `shared_history` as the session creator's statement
that the session may be shared with future members. A client sets it
when the room's history visibility is `shared` or `world_readable` at
the time it sends the key. Recipients should record it
([spec v1.19, "Shareable encryption sessions"](https://spec.matrix.org/v1.19/client-server-api/)).

- **Route 1** honours it: the SDK bundles only `shared_history`
  sessions, and shares nothing when the room's current visibility is
  `joined` or `invited`.
- **The pool does not filter on it, nor on withheld codes** ([D46][dr]).
  It decrypts only events R's homeserver has already served R, for the
  person who holds both accounts, and gives no key to anyone. This is a
  change from D12's copy, which admitted only `shared_history` sessions
  and honoured the sender's withheld codes, because the copy put keys
  into another account's store and backup.
- **History visibility still applies to events.** R decrypts only what
  R's homeserver lets R fetch.

### Revocation

There is nothing to revoke: no account holds another's keys. Turning
`security.key_pool.enabled` off, or removing an account, drops the
pooled plaintext at once
([above](#when-the-pool-is-off-or-an-account-is-not-available)).
[Q61](open-questions.md#waiting-on-upstream), which asked for a way to
forget copied sessions, no longer arises.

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
controls. A pooled row's shield is the decrypting account's view of the
sender, so cross-verification changes it only where the decrypting
account's view changes.

**Mechanism.** Both clients run in one process, so kyubi can compare
keys directly and needs no interactive SAS and no DM room.

1. A's client fetches B's identity from A's homeserver with
   `encryption().request_user_identity(B)`, which sends a `/keys/query`
   ([encryption/mod.rs L1488](https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L1488)
   *[source]*).
2. kyubi compares that identity's `master_key()` with the master key
   that B's own client holds for itself. Only if they are equal does it
   continue. The comparison is a `kyubi-core` decision over the two
   keys' bytes and the pair's `security.encryption.cross_verify` entry,
   and it returns the permission to sign ([D15][dr]).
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

Settings: `security.encryption.cross_verify` is a list of `acct-id`
pairs, at application scope, default empty. Pairs that include a Tor
account need a second confirmation, which names the linkage on both
homeservers.

The two decisions of step 2 are specified since 2026-12-07
([verification.md §25](verification.md#25-verification-actions), KV-9 to
KV-12; nothing is built): a permit for the key query of step 1, issued
only for a listed pair, and a permit to sign, made from it only when
both master keys are whole and equal. The section's readings are
[Q194](open-questions.md#for-the-user): a pair is unordered, a
`tor-external` account counts as a Tor account, two accounts of one user
ID do not cross-verify, and the pair's profiles are not asked.

## Timing linkage (D11)

**Status: [D134][dr] is accepted, [D11][dr] proposed.** Accounts that
must not be linked go in separate profiles: only an activated profile's
accounts connect, and what moves several profiles at once without the
user is spread by random delays. Within one profile kyubi makes no such
promise, and a profile or an account may turn its own start and stop
delays on (`privacy.timing.within_profile`). Accounts that act together
can be linked by colluding homeservers, even when Tor keeps their
circuits apart
([research/tor-privacy.md §2.5](research/tor-privacy.md)). The
mitigations in this document:

| Activity | Mitigation |
|---|---|
| Application start | One profile's accounts start, and no other's ([D134][dr], D241). |
| Activating or disconnecting a profile | At the user's own time. Its accounts start or stop at once, except those with `privacy.timing.within_profile`, each after its own independent random delay of 0 to `privacy.timing.startup_delay_max_secs` seconds (default 30). An account on Kyubi's own Tor also waits at its gate, with or without the setting, by an independent random delay with the same bound ([TODO.md](../TODO.md), "The first wait of a profile's accounts on Kyubi's own Tor"). |
| Two profiles that must not be seen together | `privacy.timing.apart` ([D596][dr]): they never run at the same time, and a random wait, by default of 5 to 30 minutes, lies between the end of one and the start of the other. It doesn't hide that one goes when the other comes, nor what both do over weeks. |
| Using one account of a profile only now and then | `accounts.connection.start_mode` ([D595][dr]): the account connects when the user turns to it, or only when they connect it. |
| Quitting with several active profiles | One profile at a time, in a random order with random gaps, within a bounded total. |
| Receipts, typing | Sent only from the focused panel's account. Reading a shared room in one context never marks it read in another. |
| Explicit multi-account actions ("leave with all my accounts", mutual cross-verification) | Run one account at a time, separated by independent random delays. Never in the same instant. |
| Older rows that several accounts' panels ask for in one gesture (a drag, a zoom, a workspace loaded) | One queue of turns for the workspace, for the pages that follow as well: the first account at once, each other one a random gap of one to five seconds after the latest turn or request of another. A key press goes at once, and the others keep their distance from it ([D332][dr], proposed, built 2026-12-23; [Q378](open-questions.md#for-the-user)). |
| Rooms of several accounts that open or close together (a saved layout, the previous one, a reset) | What is stored shows at once. First screens, members, votes of polls and room subscriptions are one request for each account in the same queue, the focused panel's account first; a room opened by a press asks at once ([D333][dr], proposed, built 2026-12-23). Thread, member, message and space panels of a layout, avatars and previews still ask when they open or show (`TODO.md`). |
| Key pool | Sends nothing of its own ([D46][dr]). With `security.encryption.backup_download` at `once`, a pooled decryption never fetches from the decrypting account's backup ([Backups and their download](#backups-and-their-download)). The decrypting account's residual key request was accepted ([Q121](open-questions.md#for-the-user), 2026-12-02). The requesting accounts' own reads, which can queue their own key requests ([D114][dr], proposed; [Q379](open-questions.md#for-the-user), open), run one account at a time with gaps of one to five seconds when one change opens several ([Q378](open-questions.md#for-the-user)). |
| Dehydrated-device rotation | A weekly timer per account, with a random per-account offset. |
| Server-facts refresh | A timer per account, with a random per-account phase from `phase_in` (built 2026-12-07). The period is a day, a suggestion ([Q235](open-questions.md#for-the-user); [features-and-mscs.md](features-and-mscs.md#when-the-gate-is-re-evaluated)). |
| Sign out everywhere, remove account | One account per action. Never fanned out. |
| Sending to several rooms (`/broadcast`) | Every account at once, one room at a time within each, with no delay: the same text links the accounts however the sends are timed, and the confirmation says so ([D132][dr]). Built 2026-12-22. |
| Pausing and resuming | Resuming several accounts at once staggers them with random start delays. |
| Reconnecting after a network outage | `SyncService`'s offline mode, which brings every account back within about a second, is not used ([Q72](open-questions.md#settled-by-a-test-or-prototype), [D73][dr]). Restarting each actor after its own delay waits on a core decision of when (TODO.md, timed delays). |

Every delay, order and window in this table is computed by `kyubi-core`
from random seeds that the shell draws from the OS and passes in, one
for each delay and, where several accounts are scheduled together, one
for each account ([D15][dr];
[verification.md](verification.md#11-timing-schedule), readings of
2026-12-05). The shell holds no timing logic beyond waiting for the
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
The D11 start delay is `privacy.timing.startup_delay_max_secs`, defined
in
[privacy-and-security.md](privacy-and-security.md#defaults).

| Setting | Max scope | Merge kind | Default |
|---|---|---|---|
| `accounts.names.tag` | account | replace | empty: the marker shows the user ID |
| `accounts.connection.start_mode` | account (safety order `paused` ⊑ `on-demand` ⊑ `auto`) | replace | `auto` |
| `accounts.connection.idle_pause_minutes` | account | replace | `0` (never) |
| `advanced.storage.store_profile` | application | replace | `low-memory` |
| `security.encryption.cross_verify` | application | replace | `[]` |
| `writing.composer.confirm_send` | room | replace | `never` |
| `writing.composer.read_only` | room (safety order `true` ⊑ `false`) | replace | `false` |
| `writing.composer.paste_check` | room (safety order `other-account` ⊑ `other-profile` ⊑ `never`) | replace | `other-profile` |
| `notifications.details.show_account` | account | replace | `true` |
| `notifications.messages.from_own_accounts` | room | replace | `false` |
| `security.encryption.send_to` | account | tighten-only | `cross-signed-devices` |
| `security.encryption.receive_from` | account | tighten-only | `cross-signed-or-legacy` |
| `security.encryption.strict_shields` | account | tighten-only | `false` |
| `security.encryption.dehydrated_device` | account | replace | `false` |
| `security.encryption.backup_download` | account (fixed when the client is built; safety order `once` ⊑ `once-and-per-message`) | replace | `once` |
| `security.key_pool.enabled` | profile (safety order `false` ⊑ `true`) | replace | `true` |

The `key_share.*` settings of D12's copy (`key_share.allowed`,
`key_share.share_with`, `key_share.link_acknowledged`) are withdrawn by
[D46][dr]
([configuration.md](configuration.md#initial-registry-outline)).

## Open questions

These questions in [open-questions.md](open-questions.md) bear on this
document:

- For the user:
  - [Q1](open-questions.md#for-the-user): what "sharing session keys"
    means.
  - [Q21](open-questions.md#for-the-user): the shape of a key-share
    opt-in (answered 2026-12-02: no opt-in; the key pool, D46).
  - [Q70](open-questions.md#for-the-user): what kyubi offers when a
    failed MSC4268 share aborts an invite (answered 2026-12-02: retry,
    or invite without history, at the user's choice).
  - [Q121](open-questions.md#for-the-user): the key request a pooled
    decryption can still queue (answered 2026-12-02: accepted).
  - [Q378](open-questions.md#for-the-user): how far apart the accounts
    of one fan-out go, and whether the other fan-outs share the range
    (open; the key pool's own reads use the timeline list's one to five
    seconds meanwhile).
  - [Q379](open-questions.md#for-the-user): whether the requesting
    account's own client may be read again, and so queue its own key
    request (open; D114 proposed).
- Settled by a test or prototype:
  - [Q7](open-questions.md#settled-by-a-test-or-prototype): servers
    without simplified sliding sync.
  - [Q9](open-questions.md#settled-by-a-test-or-prototype): backup of
    imported keys (does not arise under D46, 2026-12-02).
  - [Q10](open-questions.md#settled-by-a-test-or-prototype): pooled
    results under the requesting account's strict trust.
  - [Q12](open-questions.md#settled-by-a-test-or-prototype): device
    names under OAuth, and whether a name the authorization server
    derived can be cleared.
  - [Q14](open-questions.md#settled-by-a-test-or-prototype): onion
    homeservers (partly answered 2026-12-02: login works; `.well-known`
    discovery open).
  - [Q33](open-questions.md#settled-by-a-test-or-prototype): memory and
    connections per account.
  - [Q34](open-questions.md#settled-by-a-test-or-prototype):
    re-decryption across the pool when an account receives keys.
  - [Q36](open-questions.md#settled-by-a-test-or-prototype): OAuth
    through Tor Browser (answered from source 2026-12-01: paste the
    redirect URL back).
  - [Q37](open-questions.md#settled-by-a-test-or-prototype): sessions in
    Windows Credential Manager.
  - [Q71](open-questions.md#settled-by-a-test-or-prototype): restoring
    an account offline (answered by a test 2026-12-07).
  - [Q72](open-questions.md#settled-by-a-test-or-prototype):
    `SyncService` offline mode versus staggered restarts (answered
    2026-12-07: staggered).
  - [Q227](open-questions.md#for-the-user): what a restored account
    shows when its start fails.
  - [Q73](open-questions.md#settled-by-a-test-or-prototype): an
    authenticated-only media fetcher with per-account caches.
  - [Q74](open-questions.md#settled-by-a-test-or-prototype): loopback
    homeservers in tests (answered 2026-11-30: the harness allowlist).
  - [Q122](open-questions.md#settled-by-a-test-or-prototype): the
    one-time backup download on a large backup, and its failure.
- Waiting on upstream:
  - [Q15](open-questions.md#waiting-on-upstream): an in-memory export
    and import API (no longer needed under D46).
  - [Q61](open-questions.md#waiting-on-upstream): forgetting imported
    sessions (does not arise under D46).
  - [Q123](open-questions.md#waiting-on-upstream): an MSC4268 bundle
    from an inviter whose identity the invitee has not fetched is
    dropped under `cross-signed-or-legacy`.

[dr]: architecture.md#decision-records
