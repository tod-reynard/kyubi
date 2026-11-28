# Research: matrix-sdk (2026-11-28)

> Research record made on 2026-11-28 by a research agent, before the
> design docs were written. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Summary

The SDK fits this client. Several separate `Client` instances in one
process is the supported way to do multi-account, and Element X is
shipping exactly that. Points to settle before the design docs lock in:

- **Toolchain:** matrix-sdk 0.20.0 needs Rust 1.96 and the dev machine
  has 1.90.
- **Sync:** `SyncService` / `RoomListService` only work against servers
  that offer simplified sliding sync (MSC4186). Use
  `VersionBuilder::Discover`, not the default.
- **Tor:** this is a configuration job. The browser step of OAuth and
  SSO is the one leak the SDK cannot close.
- **Sharing keys between own accounts:**
  - MSC4268 (in spec v1.19) is the only spec route. It runs at invite
    time and is enabled by default.
  - Mechanical export/import works through an encrypted file, but
    imported keys always get a grey "authenticity not guaranteed"
    shield.
  - `m.forwarded_room_key` sent between different users is rejected.

All code citations below refer to tag `matrix-sdk-0.20.0`
(`https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/...`)
and `ruma-0.18.0`. Each claim is tagged [verified-source],
[verified-docs/API], or [inferred].

## 1. Versions and MSRV [verified-source]

Data from the crates.io API, 2026-11-28:

| Crate | Latest | Released | rust_version |
|---|---|---|---|
| matrix-sdk, -ui, -crypto, -sqlite, -base | 0.20.0 | 2026-11-25 | 1.96 |
| (previous) | 0.19.1 | 2026-09-18 | 1.96 |
| (previous) | 0.18.0 | 2026-06-02 | 1.93 |
| ruma | 0.18.0 | 2026-11-16 | 1.89 |
| ruma-events | 0.36.0 | 2026-11-16 | 1.89 |
| vodozemac | 0.11.2 | 2026-11-05 | 1.89 |

Workspace pins (root `Cargo.toml`):

- `rust-version = "1.96"` (L19)
- `reqwest = "0.13.5"` (L69, default-features off)
- `ruma = "0.18.0"` (L71), with features `client-api-c`, several
  `compat-*`, and
  `unstable-msc1763/3230/3401/3417/3488/3489/4075/4140/4143/4171/4195/4278/4286/4306/4308/4310`
- `vodozemac 0.11.2`
- `tokio 1.54.1`
- `eyeball 0.8.8`, `eyeball-im 0.9.1`

**Action:** current stable is Rust 1.100.1 (static.rust-lang.org channel
manifest, 2026-11-25). Run `rustup update stable` and pin it in
`rust-toolchain.toml`. Robrix and other apps track the SDK's git `main`;
for a project that wants Verus and reproducibility, pin crates.io
releases. The SDK still releases breaking changes roughly every 2–3
months.

matrix-sdk default features (`crates/matrix-sdk/Cargo.toml`):

- Defaults: `e2e-encryption`, `automatic-room-key-forwarding`, `sqlite`,
  `rustls-aws-lc-rs`.
- Opt-in: `socks` (= `reqwest/socks`), `sso-login`, `qrcode`,
  `bundled-sqlite`, `markdown`, `experimental-search`,
  `unstable-msc4388`, `unstable-msc4274` (galleries), `unstable-msc4354`
  (sticky events), `experimental-encrypted-state-events`,
  `experimental-widgets`.

## 2. Several Clients in one process

**Isolation [verified-source].**

- Each `Client` owns its stores, `OlmMachine`, event cache, send queue
  and sync.

- A grep of matrix-sdk, -ui, -base, -crypto, -sqlite and -common found
  no process-global mutable state outside tests. The non-test
  `LazyLock`s are compiled regexes in
  `matrix-sdk-base/src/deserialized_responses.rs`.

- Give each account its own directory via
  `ClientBuilder::sqlite_store(path, passphrase)` (builder L304) or
  `sqlite_store_with_config_and_cache_path` (L333).

- The four database files are fixed names inside that directory:
  - `matrix-sdk-state.sqlite3` (state_store.rs L79)
  - `matrix-sdk-crypto.sqlite3` (crypto_store.rs L69)
  - `matrix-sdk-event-cache.sqlite3` (event_cache_store.rs L73)
  - `matrix-sdk-media.sqlite3` (media_store.rs L69)

  Two accounts must never share a directory.

**Store encryption [verified-source].**

- This is not SQLCipher. `matrix-sdk-store-encryption` encrypts values
  with XChaCha20-Poly1305 and hashes keys with blake3.
- A passphrase is stretched with PBKDF2-SHA256 at 200,000 rounds.
- `SqliteStoreConfig` accepts a `Secret` (lib.rs L65):
  - `.key(&[u8])` for a raw key
  - `.passphrase()` for a human passphrase
  - `.high_entropy_passphrase()` for a random passphrase, with cheap
    re-derivation; Element X iOS moved to this in 26.10.4
- Recommendation: generate a random 32-byte key per account and store it
  in the OS keychain (Windows Credential Manager, macOS Keychain, Secret
  Service). Pass it with `.key()`.
- SQLite metadata stays in the clear: table shapes, row counts and
  timing. Value-level encryption also cannot hide access patterns.

**Memory and threads [verified-source].**

- `SqliteStoreConfig::new` sets
  `pool_max_size = max(2, physical_cpus * 4)` per store (L126). One
  account therefore has up to four pools.
- With N accounts, use `SqliteStoreConfig::with_low_memory_config`
  (L147): one connection per physical core, 500 KB cache, 2 MB journal
  limit. Alternatively tune `pool_max_size`, `cache_size` and
  `journal_size_limit` yourself.
- `ClientBuilder::with_event_cache(bool)` (new in 0.20) can turn off the
  event cache and LatestEvents for a lightweight background client.

**Runtime [inferred].** The SDK's executor wraps `tokio::spawn` on
native targets (matrix-sdk-common depends on tokio `rt`), so every
Client must live inside a tokio runtime. GPUI has its own executor, so
plan a dedicated multi-thread tokio runtime and bridge to GPUI with
channels or `eyeball` subscribers. One runtime can drive all accounts.

**Sync per client [verified-source].** Build one
`SyncService::builder(client)` (sync_service.rs L620) per account.
Useful builder methods:

- `.with_offline_mode()` (L845)
- `.with_share_pos()`
- `.with_room_list_conn_id()`
- `.with_room_list_timeline_limit()`

Each service runs its own sliding sync connection plus an encryption
sync. `cross_process_store_config` (builder L624) and
`NotificationProcessSetup::MultipleProcesses` exist only for a separate
notification process (iOS NSE). A desktop app can use `SingleProcess`.

## 3. matrix-sdk-ui building blocks [verified-source]

**SyncService / RoomListService.**

- `RoomListService::new_with(client, share_pos, conn_id, timeline_limit)`
  builds on `client.sliding_sync()`, with the account_data, receipts,
  typing and profiles extensions. It adds the thread subscriptions
  extension when enabled.
- API: `all_rooms()`, `room(id)`, `set_room_subscriptions` /
  `remove_room_subscriptions`, `sync_indicator`.
- Filters in `room_list_service/filters/`: all, any, not, category,
  favourite, low_priority, invite, joined, non_left, unread /
  read_receipts, space, fuzzy and normalized name match,
  deduplicate_versions, identifiers.
- Sorters are in `room_list_service/sorters/`.

**Timeline.** Created with `TimelineBuilder::new(&room)` and these
options:

- `.with_focus(TimelineFocus)`
- `.event_filter(F)` (builder.rs L134)
- `.add_failed_to_parse(bool)` (L148)
- `.track_read_marker_and_receipts(...)`
- `.with_date_divider_mode(...)`
- `.with_unable_to_decrypt_hook(...)`

`TimelineFocus` (timeline/mod.rs L147–171) has four variants:

- `Live { hide_threaded_events: bool }`
- `Event { target, num_context_events, thread_mode: TimelineEventFocusThreadMode }`.
  `ForceThread` or `Automatic { hide_threaded_events }` (L177).
- `Thread { thread_id }`
- `PinnedEvents`

Thread-related pieces:

- **Threading switch:**
  `ThreadingSupport::Enabled { with_subscriptions: bool } | Disabled`
  (matrix-sdk-base/src/client.rs L193), set through
  `ClientBuilder::with_threading_support` (L635).
- **Thread list:**
  `timeline::thread_list_service::ThreadListService::new(room)`, with
  `paginate()`, `items()` and `subscribe_to_items_updates()`.
  `ThreadListItem` carries `root_event`, `latest_event` and
  `num_replies` (wraps `Room::list_threads(ListThreadsOptions)`,
  room/mod.rs L4548).
- **Thread subscriptions (MSC4306/MSC4308):**
  - `Room::subscribe_thread(root, automatic: Option<OwnedEventId>)`
    (L4605)
  - `subscribe_thread_if_needed` (L4664)
  - `unsubscribe_thread` (L4694)
  - `fetch_thread_subscription` (L4737)
  - Client-wide task: `client/thread_subscriptions.rs`
- **Threaded receipts:** `Timeline::mark_as_read` /
  `send_single_receipt` choose the `ReceiptThread` from the focus
  (controller/mod.rs L183): `Thread(root)` for a thread timeline, `Main`
  for a threaded live timeline, otherwise `Unthreaded`. The low-level
  call is `Room::send_single_receipt(type, ReceiptThread, event_id)`
  (L2285).

**Spaces.** `spaces::SpaceService::new(client)` (spaces/mod.rs L146)
provides:

- Queries: `top_level_joined_spaces` plus a `subscribe_` variant,
  `space_filters()` (to feed room-list space filters),
  `editable_spaces`, `joined_parents_of_child`,
  `top_level_ancestors_of`.
- Edits: `add_child_to_space`, `remove_child_from_space`,
  `leave_space -> LeaveSpaceHandle`.
- `space_room_list(space_id) -> SpaceRoomList` (room_list.rs L104): a
  paginated hierarchy with `paginate()` and
  `subscribe_to_room_updates()`.

**Others.**

- `NotificationClient`: `get_notification(s)`,
  `get_notification_with_sliding_sync`, `get_notification_with_context`.
- `UnableToDecryptHook`.
- `search_service::SearchService` (requires `experimental-search`).
- `image_packs`.

## 4. Sliding sync status

- **SDK [verified-source]:** proxy-based MSC3575 is gone.
  `sliding_sync::Version` is `None | Unstable | Stable`
  (sliding_sync/client.rs L42).
  - `Unstable` checks `/versions` for `org.matrix.simplified_msc3575`;
    `Stable` checks `org.matrix.simplified_msc3575.stable`.
  - `VersionBuilder` (L98) offers
    `None | Unstable | Stable | DiscoverUnstable | DiscoverStable | Discover`.
  - `ClientBuilder` defaults to `Unstable` with no discovery (builder
    L159).
  - `SlidingSyncBuilder::build` fails with `VersionIsMissing` when the
    version is `None` (builder.rs L279). `RoomListService` is therefore
    unusable on servers without MSC4186.
  - **Recommendation:** use
    `sliding_sync_version_builder(VersionBuilder::Discover)` and show a
    clear "server unsupported" error.
- **Spec [verified-docs/API]:** MSC4186 was accepted and merged in the
  MSC repo on 2026-06-29 (label `spec-pr-missing`). It is not in any
  spec release up to v1.19 (released 2026-07-08).
- **Synapse [verified-source]:** latest release v1.166.0 (2026-11-24).
  - `msc3575_enabled` defaults to `True` and advertises the unstable
    `org.matrix.simplified_msc3575` flag
    (`synapse/config/experimental.py` L124,
    `rust/src/handlers/versions.rs`).
  - `msc4306_enabled` (thread subscriptions) defaults to `False`.
  - Synapse does not yet advertise `.stable`.
- Other servers (Conduit forks and others) are not verified here.

## 5. Authentication [verified-source]

| Method | API | Notes |
|---|---|---|
| Password (legacy) | `client.matrix_auth().login_username(id, pw)` → `LoginBuilder` (matrix/mod.rs L175); also `login_identifier`, `login_token` (L287), `login_custom` | |
| Legacy SSO | `login_sso(...)` (L407) | Needs feature `sso-login`, which starts a local axum redirect server |
| OAuth 2.0 / MAS (MSC3861, in spec v1.15; MSC4191 account management in v1.18) | `client.oauth()`: `register_client` / `restore_registered_client`, then `login(redirect_uri, device_id, registration_data: Option<ClientRegistrationData>, scopes)` → `OAuthAuthCodeUrlBuilder` (`prompt`, `login_hint`, `user_id_hint`, `build()`); then `finish_login(UrlOrQuery)`; `refresh_access_token`; `logout` | `OAuthSession` became serde-serializable in 0.20 |
| QR login (MSC4108) | `oauth().login_with_qr_code(reg)` (L410) with `.scan(&QrCodeData)` / `.generate()`; `grant_login_with_qr_code()` (L419) for an existing device | OAuth-only. MSC4108 itself is still open (proposed FCP, disposition merge). |
| QR login (MSC4388) | feature `unstable-msc4388`; probe with `oauth().msc_4388_rendezvous_server_supported()` | MSC4388 was accepted 2026-11-18 |

For OAuth on desktop, use a loopback redirect or a custom URI scheme and
open the system browser.

## 6. Device display names (privacy)

- **Legacy login [verified-source]:** `LoginBuilder` initializes
  `initial_device_display_name: None` (login_builder.rs L99) and sends
  it only when `.initial_device_display_name()` is called (L137, L262).
  No hostname or OS is added; there is no hostname code in the crate.
  - Other apps choose their own names: Element X Android hard-codes
    "Element X Android"; Robrix uses "robrix-un-pw" / "robrix-sso".
- **Default User-Agent [verified-source]:** the builder sends
  `matrix-rust-sdk` (http_client/native.rs L242). The server records and
  shows this UA, so override it with `.user_agent()` or your own client,
  for example a generic "kyubi".
- **Dehydrated devices [verified-source]:** the default name is the
  constant `"Dehydrated device"` (dehydrated_devices.rs L93).
- **OAuth/MAS [verified-docs/API, from a 2025 PR; current behavior not
  re-verified]:** the SDK sends no display name in the OAuth flow. MAS
  PR #4459 (merged 2025-04-30) computes a name such as "Element on
  Safari for macOS" from the client's registered `client_name` and the
  browser's User-Agent. That can reveal the OS and browser.
  - Mitigation: call `client.rename_device(device_id, name)`
    (client/mod.rs L3549, `PUT /devices/{id}`) right after login.
  - The PR says MAS does not sync later renames back, so MAS's own
    session list may keep the computed name.
  - Keep `client_name` in `ClientMetadata` generic.
- Listing and deleting devices: `client.devices()` (L3379),
  `delete_devices`.

## 7. Custom HTTP client and Tor

**APIs [verified-source].**

- `ClientBuilder::proxy(url)` (L446) applies `reqwest::Proxy::all(url)`
  (native.rs L271). Its doc comment still says "only HTTP proxies are
  supported".
- The crate has a `socks` feature that maps to `reqwest/socks`.
  [inferred from the reqwest docs] With that feature,
  `socks5h://127.0.0.1:9050` resolves DNS through the proxy; `socks5://`
  resolves locally and leaks DNS.
- `ClientBuilder::http_client(reqwest::Client)` (L497) takes a concrete
  reqwest 0.13 client and replaces the builder's settings. `proxy`,
  `user_agent`, `disable_ssl_verification` and the root-certificate
  settings no longer apply, so set them on your reqwest builder. Keep
  `min_tls_version(TLS_1_2)`, which the SDK's own builder sets.

**Coverage [verified-source].**

- OAuth uses `client.inner.http_client` (oauth/mod.rs L288).
- QR rendezvous uses the same client (qrcode/login.rs L444, grant.rs
  L409, rendezvous_channel).
- Every bare `reqwest::Client::new()` I found is inside a `#[cfg(test)]`
  module: msc_4108.rs, msc_4388.rs (module at L280), grant.rs,
  secure_channel, and builder tests (L1027+). The one at builder L937 is
  wasm-only.
- Well-known discovery, media and sliding sync all go through the
  client's HTTP client.

**Leaks outside the SDK [inferred].**

- The system browser during OAuth or SSO.
- Any widget or Element Call webview.
- Push gateways (desktop does not use them).
- Notification avatars fetched by the OS.

**Tor recommendation.** Build one reqwest client per account so Tor's
SOCKS isolation separates circuits per account, for example with a
different SOCKS username per account. Use
`.proxy(Proxy::all("socks5h://..."))` and a generic UA. Pass it via
`http_client()`.

**Toolchain note.** Default `rustls-aws-lc-rs` brings `aws-lc-rs`. Its
Windows build requirements (CMake, NASM) are not verified here.

## 8. Custom events and MSCs

**ruma 0.18 [verified-source].** Large feature set:

- `unstable-msc*` flags including 4108, 4186, 4268?, 4306, 4308, 4354,
  4388, 4380, 4559, 4560
- `unstable-extensible-events`, `compat-*`
- `--cfg ruma_unstable_exhaustive_types` removes `#[non_exhaustive]`
  from the generated enums

Custom content uses the derive (ruma-macros docs):

```rust
#[derive(Clone, Debug, Deserialize, Serialize, EventContent)]
#[ruma_event(type = "org.example.foo", kind = MessageLike)]
struct FooEventContent { /* ... */ }
```

Container attributes:
`kind = MessageLike | State | GlobalAccountData | RoomAccountData | ToDevice | EphemeralRoom`,
`alias = "..."` (stable/unstable type pairs), `state_key = T`,
`custom_redacted`, `custom_possibly_redacted`, `without_relation`. Field
attributes: `skip_redaction`, `type_fragment`.

**Sending [verified-source].**

- `Room::send(impl MessageLikeEventContent)` (L2659)
- `Room::send_raw(event_type, json)` (L2743)
- `send_state_event` / `send_state_event_raw` (L3441)
- Send queue: `RoomSendQueue::send` / `send_raw` for local echo
- New in 0.20: delayed events (MSC4140) via `into_delayed`, sticky
  events, and `Client::subscribe_to_custom_to_device_messages`
- `Timeline::send` takes `AnyMessageLikeEventContent`, so it does not
  accept custom types directly

**Receiving [verified-source].**

- `Client::add_event_handler` / `add_room_event_handler` /
  `observe_events` with your own
  `SyncMessageLikeEvent<FooEventContent>`.
- In the timeline, events whose type ruma does not know become
  `MsgLikeKind::Other(OtherMessageLike)`, which carries only
  `event_type()` (other.rs L22). Read the payload with
  `EventTimelineItem::original_json()` / `latest_json()`
  (event_item/mod.rs L516/L533).
- `default_event_filter` (controller/mod.rs L293) returns `false` for
  unknown message-like content and for unknown msgtypes. It returns
  `true` for every state event, so custom state events appear as
  `OtherState`.
- **Design consequence:** install a composed `event_filter` that lets
  your registered custom types through and otherwise delegates to
  `default_event_filter`. Build a renderer registry keyed on the event
  type string, with a parser over `original_json()`. That gives an MSC
  plug-in point that needs no SDK fork. Aggregations (edits or reactions
  on custom types) are not extensible through this path.

## 9. Crypto [verified-source]

**Facades.** `client.encryption()` gives:

- `bootstrap_cross_signing(_if_needed)`
- `recovery()`: `enable()`, `recover(key)`, `reset_key`,
  `reset_identity`, `is_last_device`, `state_stream`
- `backups()`, `secret_storage()`
- `dehydrated_devices()`: `create`, `rehydrate`, `start`, `delete`
- `import_secrets_bundle`
- `get_user_identity` / `get_device`, with `request_verification`

Verification uses `VerificationRequest::accept`, `start_sas`,
`generate_qr_code`, `scan_qr_code`. `EncryptionSettings` contains
`auto_enable_cross_signing`, `backup_download_strategy` and
`auto_enable_backups`.

**Invisible crypto / exclude insecure devices.** MSC4153 was merged into
spec v1.18. The SDK defaults are not strict:

- `CollectStrategy::default() = AllDevices` (share_strategy.rs L52)
- `DecryptionSettings.sender_device_trust_requirement = TrustRequirement::Untrusted`
  (builder L177–179)

For "exclude insecure devices", set
`with_room_key_recipient_strategy(CollectStrategy::IdentityBasedStrategy)`
and
`with_decryption_settings(DecryptionSettings { sender_device_trust_requirement: TrustRequirement::CrossSignedOrLegacy })`.
`CrossSigned` and `OnlyTrustedDevices` are stricter options.

**Shields.** Use `EventTimelineItem::get_shield(strict)`.
`ShieldStateCode` is one of:

- `AuthenticityNotGuaranteed`
- `UnknownDevice`
- `UnsignedDevice`
- `UnverifiedIdentity`
- `VerificationViolation`
- `MismatchedSender`

`DeviceLinkProblem::InsecureSource` means the key came from a file
import, a legacy backup or a forward.

**MSC4268 (spec v1.19).**

- Enabled by default; disable with
  `with_enable_share_history_on_invite(false)`.
- `Room::invite_user_by_id` (L2140) calls `share_room_history`
  (shared_room_history.rs L29). That function:
  - requires the inviter's cross-signing identity;
  - skips the share when history visibility is `joined` or `invited`;
  - downloads backup keys for the room;
  - builds a bundle of sessions with `shared_history == true`, listing
    the others as withheld with code `HistoryNotShared`;
  - uploads the bundle as an encrypted file and sends a pointer over Olm
    to-device.
- On the receiving side, the bundle is accepted only when all of these
  hold (`should_accept_key_bundle` L149, `receive_room_key_bundle`):
  - this client accepted the invite;
  - the room is now Joined;
  - the bundle sender equals the inviter;
  - it arrives within one day of accepting (L189–194);
  - the inviter's device is at least TOFU-trusted (`SenderUnverified` or
    `SenderVerified`).
- Sessions imported this way get `imported: true` and `forwarder_data`
  (inbound.rs L776–812). The timeline exposes this via
  `EventTimelineItem::forwarder()` and `forwarder_profile()`
  (L336/L344).

## 10. Sharing session keys between the user's own local accounts

**Mechanics.** A Megolm inbound session is bound to a room ID and the
creator's claimed Curve25519/Ed25519 keys, not to the recipient's user
ID. B can decrypt anything A could, provided B can fetch the events,
i.e. B is a member and history visibility permits.

**Route 1 (recommended): MSC4268 on invite.**

- If A invites B, the key bundle flows with no custom code.
- Limits:
  - only at invite time;
  - only sessions flagged `shared_history`;
  - only when A is cross-signed;
  - only within the one-day acceptance window;
  - not for rooms both accounts already share.
- Cross-user verification between A and B is optional but useful.
  Because both clients run in the same process, the app can drive SAS on
  both sides. That upgrades A↔B to verified, so the forwarded messages
  carry a known forwarder.

**Route 2: local export and import.**

- `Encryption::export_room_keys(path, passphrase, predicate)`
  (encryption/mod.rs L1866) on A, then
  `import_room_keys(path, passphrase)` (L1927) on B.
- The in-memory variants (`OlmMachine::store().export_room_keys` and
  `import_exported_room_keys`, crypto store/mod.rs L1525–1651) are not
  reachable from `Client`: `olm_machine()` is `pub(crate)` (L637), and
  `olm_machine_for_testing` exists only with feature `testing`.
- Use a temp file with a random passphrase, then delete it. Filter with
  `|s| s.room_id() == room && s.shared_history()` to match spec
  semantics.
- Imported sessions get `imported: true` and `SenderData::legacy()`
  (inbound.rs L816–855). `Device::is_owner_of_session` always returns
  false for imported sessions (identities/device.rs L187–212), so trust
  can never be upgraded later.
- Effect on shields: grey `AuthenticityNotGuaranteed` in lax mode, red
  in strict mode.
- Effect on decryption by `TrustRequirement` (machine/mod.rs
  L2326–2398):
  - `Untrusted`: decrypts.
  - `CrossSignedOrLegacy`: decrypts, because import sets
    `legacy_session: true`. This is my reading of the code and is not
    tested.
  - `CrossSigned`: refuses.
- The SDK exposes no forwarder attribution on this path.

**Route 3: `m.forwarded_room_key` across users. Not viable.**

- Sending: `should_share_key` (gossiping/machine.rs L749) answers other
  users only when the session was originally shared with that exact
  device.
- Receiving: `should_accept_forward` (around L1124–1133) accepts only
  from own verified devices.

**Security implications.**

- Each copy of a key widens the blast radius. Compromise of either
  account's store, or of B's server-side backup, exposes A's history.
  [inferred] Imported keys get `backed_up=false`, so B's backup would
  likely upload them.
- An attacker controlling B could also get the keys if B were not truly
  the same person. Gate Route 2 behind an explicit per-room or per-space
  opt-in, and offer it only for accounts logged in on this client.
- Route 2 silently contradicts other members' expectations when history
  visibility is `joined`. Always honor `shared_history`.
- Imported keys cannot prove who sent a message. Show a distinct
  "decrypted with keys from your other account @A" badge. Do not hide
  the shield.

## 11. Reference apps

| App | Stack | Multi-account |
|---|---|---|
| Element X Android | matrix-rust-components via the FFI (`bindings/matrix-sdk-ffi`) | Shipped in v26.10.0 (2026-10-16): "Announce multi-account support", all accounts kept live, per-account notifications and verification. v26.10.1 fixed duplicate key backup and lost cross-signing keys after adding an account. [verified-docs/API] |
| Element X iOS | Same FFI | In development behind a flag as of 26.11.3 (2026-11-18). PRs: "Keep every signed-in account live", "Hook up adding/switching accounts". [verified-docs/API] |
| Fractal 14.1 | GTK4, Rust | README: "Log into multiple accounts at once". Whether all accounts sync concurrently is not verified (GitLab blocked fetches). |
| iamb | TUI, matrix-sdk | Several `[profiles.*]` in TOML, but one profile per run (`-P`). Per-profile overrides of settings, layout and theme are a useful model for kyubi's scopes. [verified-docs] |
| Robrix 1.0.0-beta.7 | Makepad, matrix-sdk git main | Single account: `static CLIENT: Mutex<Option<Client>>` and `static SYNC_SERVICE` in `src/sliding_sync.rs` (around L3913/L3943). It has a dock and tab UI comparable to tiling. [verified-source] |

## Key facts

- matrix-sdk, matrix-sdk-ui, matrix-sdk-crypto, matrix-sdk-sqlite and
  matrix-sdk-base 0.20.0 were released 2026-11-25 with rust_version
  1.96. Rust 1.90 cannot build them; current stable is 1.100.1.
  (read-source-or-docs) <https://crates.io/api/v1/crates/matrix-sdk> ;
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/Cargo.toml#L19> ;
  <https://static.rust-lang.org/dist/channel-rust-stable.toml>>
- ruma 0.18.0 (2026-11-16, MSRV 1.89) and ruma-events 0.36.0; the SDK
  pins reqwest 0.13.5, vodozemac 0.11.2 and tokio 1.54.1.
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/Cargo.toml#L69-L125>
- ClientBuilder::http_client(reqwest::Client) replaces the builder's
  proxy, user_agent, TLS and root-certificate settings.
  ClientBuilder::proxy uses reqwest::Proxy::all, and the crate's 'socks'
  feature enables reqwest/socks. The default User-Agent is
  'matrix-rust-sdk'. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/builder/mod.rs#L446-L497> ;
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/http_client/native.rs#L241-L275>>
- OAuth and QR-login code paths reuse the Client's HTTP client. The bare
  reqwest::Client::new() calls in qrcode/ and builder are
  inside #[cfg(test)] modules, or wasm-only. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/authentication/oauth/mod.rs#L288>
- Legacy login sends no device display name unless
  initial_device_display_name() is called; the field defaults to None.
  Dehydrated devices default to the name 'Dehydrated device'.
  Client::rename_device renames a device afterwards.
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/authentication/matrix/login_builder.rs#L99-L138> ;
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/dehydrated_devices.rs#L93> ;
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/client/mod.rs#L3549>>
- MAS computes a device name for OAuth sessions from client_name and the
  browser User-Agent (e.g. 'Element on Safari for macOS') and does not
  sync later renames back. (read-source-or-docs)
  <https://github.com/element-hq/matrix-authentication-service/pull/4459>
- The SQLite store uses value-level encryption (XChaCha20-Poly1305,
  blake3 key hashing, PBKDF2 at 200k rounds for passphrases), not
  SQLCipher. Secret can be Key, PassPhrase or HighEntropyPassPhrase.
  Default pool size is max(2, physical_cpus*4) per store;
  with_low_memory_config exists. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-sqlite/src/lib.rs#L65-L160>
- TimelineFocus has the variants Live{hide_threaded_events},
  Event{target,num_context_events,thread_mode}, Thread{thread_id} and
  PinnedEvents. Threaded timelines send ReceiptThread::Thread(root) or
  ReceiptThread::Main receipts. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/mod.rs#L147-L200>
- Thread support: ThreadListService (paginate/items) in matrix-sdk-ui,
  Room::subscribe_thread/unsubscribe_thread/fetch_thread_subscription
  (MSC4306), and ThreadingSupport::Enabled{with_subscriptions}.
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/mod.rs#L4548-L4737>
- SpaceService provides top_level_joined_spaces, space_filters,
  space_room_list -> SpaceRoomList (paginated),
  add_child_to_space/remove_child_from_space and leave_space.
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/spaces/mod.rs#L146>
- Sliding sync Version is None|Unstable|Stable, and the ClientBuilder
  default is Unstable without discovery. Building sliding sync with
  Version::None fails with VersionIsMissing. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/sliding_sync/client.rs#L42-L122>
- MSC4186 was accepted and merged in the MSC repo on 2026-06-29 but is
  not in spec v1.19. Synapse enables msc3575 by default and advertises
  only the unstable flag; msc4306 is off by default.
  (read-source-or-docs)
  <https://github.com/matrix-org/matrix-spec-proposals/pull/4186> ;
  <https://raw.githubusercontent.com/element-hq/synapse/develop/synapse/config/experimental.py>>
- Spec status: MSC4268 (encrypted history sharing) is in v1.19, MSC4153
  is in v1.18, MSC3861 is in v1.15, MSC4108 is still open, MSC4388 was
  accepted 2026-11-18, and MSC4306/MSC4308 are open.
  (read-source-or-docs)
  <https://spec.matrix.org/latest/changelog/v1.19/> ;
  <https://api.github.com/repos/matrix-org/matrix-spec-proposals/pulls/4388>>
- The default timeline event filter drops unknown or custom message-like
  events and keeps all state events. Unknown message-like events that
  pass a custom filter become MsgLikeKind::Other(OtherMessageLike), and
  their raw JSON is available via original_json(). (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-ui/src/timeline/controller/mod.rs#L293-L370>
- The SDK defaults are CollectStrategy::AllDevices and
  TrustRequirement::Untrusted. MSC4153 behavior requires
  IdentityBasedStrategy plus CrossSignedOrLegacy. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/session_manager/group_sessions/share_strategy.rs#L52-L85>
- Keys imported from a file get imported=true and SenderData::legacy().
  is_owner_of_session always returns false for imported sessions, so
  they show DeviceLinkProblem::InsecureSource
  (AuthenticityNotGuaranteed) permanently. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/olm/group_sessions/inbound.rs#L816-L855> ;
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/identities/device.rs#L187-L212>>
- Forwarded room keys are accepted only from own verified devices, and
  sessions are re-shared to other users only when the session was
  previously shared with that exact device. (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-crypto/src/gossiping/machine.rs#L749-L787>
- MSC4268 sharing runs from Room::invite_user_by_id when enabled (the
  default). It requires the inviter's cross-signing and shares only
  shared_history sessions. The receiver accepts only from the inviter,
  after joining, within one day, and only if the sender is TOFU-trusted
  or verified. The sessions carry forwarder data shown via
  EventTimelineItem::forwarder(). (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/room/shared_room_history.rs#L29-L194>
- OlmMachine is not public on Client outside the 'testing' feature, so
  app-level key transfer must use the file-based
  Encryption::export_room_keys(path, passphrase, predicate) and
  import_room_keys(path, passphrase). (read-source-or-docs)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk/src/encryption/mod.rs#L637>
- Element X Android shipped multi-account in v26.10.0 (2026-10-16).
  Element X iOS has it behind a flag in development as of 26.11.3.
  (read-source-or-docs)
  <https://github.com/element-hq/element-x-android/releases/tag/v26.10.0> ;
  <https://github.com/element-hq/element-x-ios/releases>>
- Robrix holds a single global Client (static CLIENT:
  Mutex<Option<Client>>), so it is single-account. (read-source-or-docs)
  <https://github.com/project-robius/robrix/blob/main/src/sliding_sync.rs>
- iamb supports several profiles in config.toml but runs one profile per
  process (-P). (read-source-or-docs) <https://iamb.chat/configure.html>
- Fractal's README advertises logging into multiple accounts at once.
  Whether all accounts sync concurrently is unverified.
  (read-source-or-docs)
  <https://gitlab.gnome.org/World/fractal/-/raw/main/README.md>
- socks5h:// proxy URLs passed to ClientBuilder::proxy, with the 'socks'
  feature, resolve DNS through Tor. (inferred)
  <https://docs.rs/reqwest/0.13.5/reqwest/struct.Proxy.html>
- Every Client must run inside a tokio runtime, which needs bridging to
  GPUI's executor. (inferred)
  <https://github.com/matrix-org/matrix-rust-sdk/blob/matrix-sdk-0.20.0/crates/matrix-sdk-common/Cargo.toml>

## Open questions

- Do Conduit forks (continuwuity, tuwunel) and other non-Synapse servers
  support simplified sliding sync, and which /versions flag do they
  advertise?
- Does rename_device (PUT /devices/{id}) stick on MAS-backed
  homeservers, or does MAS restore its computed name?
- Does a reqwest client built with socks5h work end to end through Tor
  with the SDK, including well-known discovery and media? Not tested
  here. Can arti run in-process without a SOCKS port, for example
  through a custom reqwest connector?
- What are aws-lc-rs build requirements on Windows (CMake, NASM) for the
  default rustls-aws-lc-rs feature, and is rustls with ring a viable
  alternative feature set?
- What is Fractal's current matrix-sdk pin, does it keep all accounts
  syncing, and how does it name devices? GitLab returned 406 to
  automated fetches.
- With TrustRequirement::CrossSignedOrLegacy, do file-imported keys
  actually decrypt after sender-data recalculation (owner_check_failed
  may flip legacy_session)? This needs an integration test.
- Do keys imported into account B get uploaded to B's server-side key
  backup (backed_up=false on import)? Verify, and decide whether that is
  acceptable.
- Will a public in-memory export/import API or a manual MSC4268 'share
  history now' API (share_room_history is pub(super)) be accepted
  upstream, so kyubi can share history with an already-joined own
  account?
