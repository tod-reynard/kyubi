# matrix-sdk in kyubi

This is the kyubi-specific companion to the generic `matrix-sdk` skill
in
[.agents/skills/matrix-sdk/](../../.agents/skills/matrix-sdk/SKILL.md).
An agent loads the skill for matrix-rust-sdk itself (builder defaults,
sync, timelines, encryption, transport, the 33 gotchas and their source
evidence) and reads this file for kyubi's choices: the pinned versions,
which crate each piece of Matrix code goes in, kyubi's names, paths and
setting keys, the value kyubi picks wherever the skill says
"Recommended", worked examples, and the gotchas only kyubi has. Where
the skill's defaults and this file differ, this file and the design
documents it links win, as the skill's first move says.

kyubi talks to Matrix only through matrix-sdk, matrix-sdk-ui and ruma,
one `Client` per account ([D4][dr], accepted). The binding working rules
are in
[AGENTS.md](../../AGENTS.md#rules-that-bind-from-the-first-line-of-code),
and the design is in the documents linked below. This file restates
neither at length. It links them and states only what an implementer
needs. Where this file and a design document disagree, the design
document decides, and this file is fixed in the same commit.

Status: **built in part**, checked 2026-12-18. `kyubi-matrix` holds the
account actor and `build_client` since milestone M2 (2026-11-30), and
encryption, verification and the key pool since M5 (2026-12-02 and
2026-12-03; [milestones.md](../milestones.md)). A crate, function, type,
file or test named `kyubi*` below is not by that alone built, and drift
between this file and the code is fixed in the same commit that finds it
([AGENTS.md, Skills](../../AGENTS.md#skills)). Decision IDs (D4,
D12, ...) are the [decision records][dr]; Q-numbers are in
[open-questions.md](../open-questions.md). Status words follow
[AGENTS.md](../../AGENTS.md#changing-the-design): **decided** is backed
by an accepted D-record, **proposed** is a recommendation not yet
depended on, **open** has a Q-number, and a passing test is **tested**,
never verified. Records cited here: D1, D4, D5, D6, D14, D15, D16, D18,
D20, D23, D25, D26 and D46 are accepted; D11, D12, D13 and D22 are
proposed, and D12's local copy is superseded by D46.

## Contents

- [Versions and features](#versions-and-features)
- [Which document governs what](#which-document-governs-what)
- [Crates and names](#crates-and-names)
- [Paths and identifiers](#paths-and-identifiers)
- [Decisions that live in kyubi-core](#decisions-that-live-in-kyubi-core)
- [Building a Client](#building-a-client)
- [Onboarding, login and sessions](#onboarding-login-and-sessions)
- [Privacy defaults and their settings](#privacy-defaults-and-their-settings)
- [Sync, room list and send queue](#sync-room-list-and-send-queue)
- [Timelines, threads and spaces](#timelines-threads-and-spaces)
- [Encryption and key sharing](#encryption-and-key-sharing)
- [Custom events and feature modules](#custom-events-and-feature-modules)
- [Transport and Tor](#transport-and-tor)
- [Tests](#tests)
- [Worked examples](#worked-examples)
- [Gotchas specific to kyubi](#gotchas-specific-to-kyubi)
- [Review checklist](#review-checklist)
- [Open questions](#open-questions)

## Versions and features

[dependencies.md, kyubi-matrix: the Matrix stack](../dependencies.md#kyubi-matrix-the-matrix-stack)
and [kyubi-net: HTTP](../dependencies.md#kyubi-net-http) are
authoritative. Until a lockfile exists, they and the upstream tag
`matrix-sdk-0.20.0` are the version source; once `Cargo.lock` exists, it
is. As recorded there (checked 2026-11-28 and 2026-11-29; the matrix-sdk
family moved to 0.21.0 on 2027-01-01, [D1172][dr]):

| Crate | Version | Used in | Features |
|---|---|---|---|
| `matrix-sdk` | `0.21.0` (2026-12-17) | `kyubi-matrix`; feature crates through it | defaults kept, plus `bundled-sqlite`, `qrcode`, `sso-login`, `experimental-send-custom-to-device` (D1100); `unstable-msc4388` and `unstable-msc4354` only when a module in the default set needs them; not `socks`, which only forwards to `reqwest/socks` |
| `matrix-sdk-ui` | `0.21.0` | `kyubi-matrix` | default `rustls-aws-lc-rs`; not `experimental-search`, whose index names files by room ID (D360) |
| `matrix-sdk-base` | `0.21.0` | `kyubi-matrix`, directly | none; it is a direct dependency only for `CollectStrategy`, `DecryptionSettings` and `TrustRequirement`, which matrix-sdk does not re-export ([crate map](../architecture.md#crate-map)). Keep it at matrix-sdk's version |
| `ruma` | `0.18.0` (2026-11-16) | `kyubi-feature-api`, `kyubi-feature-*`, `kyubi-matrix` | each module enables the `unstable-mscNNNN` features it needs; the cfg `ruma_unstable_exhaustive_types` stays unset |
| `reqwest` | `0.13.5` (2026-09-08) | `kyubi-net` only | `default-features = false`, then `rustls`, `socks`, `http2`, `gzip`, `stream` |
| `eyeball-im` | `0.9.1` | `kyubi-matrix`, `kyubi-ui` | default |
| `matrix-sdk-test` | `0.21.0`, through `testing` | dev-dependency | none |

- Pin crates.io releases, never git `main` ([D4][dr]). The workspace
  toolchain is Rust 1.100.0 ([D1][dr]); matrix-sdk 0.21 needs 1.96.
- A source line cited below at 0.20.0 or 0.20.1 was read there. What
  0.21.0 changed of it was corrected on 2027-01-01, from a comparison of
  both sources; the line numbers were not.
- Never in `kyubi-net`: a second TLS backend (`native-tls` and its
  variants), reqwest's `cookies`, `hickory-dns` or `system-proxy`
  features. cargo-deny bans `system-proxy`, `default-tls` and the
  native-tls features ([cargo-deny](../dependencies.md#cargo-deny),
  [D20][dr]), and the
  [feature-unification audits](../dependencies.md#feature-unification-audits)
  check that. The key exchange is `network.connections.key_exchange`'s:
  the rustls configuration is built in `kyubi-net`'s `tls.rs` and handed
  to reqwest whole, so reqwest's own TLS options (`tls_version_min`,
  `tls_certs_only`) do nothing there ([D720][dr]).
- A bump follows [Bump cadence](../dependencies.md#bump-cadence): one
  change moves every matrix-sdk crate, ruma and the ruma features
  together, after reading the CHANGELOGs. Re-read every API the skill
  and this file name at the new tag and update both in the same commit
  (proposed; see the AGENTS.md proposal returned with this file).

## Which document governs what

| Area | Authority |
|---|---|
| Building, restoring and removing a `Client`; sessions; account states; the navigator (D38); encryption per account; the key pool and MSC4268 on invite; timing linkage | [accounts-and-crypto.md](../accounts-and-crypto.md) |
| Network policies, the one HTTP client constructor, fail-closed rules, the `kyubi-tor` helper, login without leaving Tor, Matrix leak controls, the egress inventory and review, fingerprinting, clipboard | [privacy-and-security.md](../privacy-and-security.md) |
| Feature modules, the gate and its tiers, event types and identifier tiers, the timeline filter, renderers, threads, spaces, the MSC roadmap | [features-and-mscs.md](../features-and-mscs.md) |
| Setting keys, their scopes, merge kinds and safety orders | [configuration.md](../configuration.md#initial-registry-outline) |
| `TimelineRow` fields, the timeline view, focus rules for receipts | [ui-and-keyboard.md](../ui-and-keyboard.md#what-the-timeline-stream-carries) |
| What `kyubi-core` proves about each decision, verified islands, exception classes | [verification.md](../verification.md) |
| Mock-server, real-server and wire tests, the harness allowlist, `kyubi-ctl` | [testing-and-automation.md](../testing-and-automation.md) |
| Versions, features, bans | [dependencies.md](../dependencies.md) |

## Crates and names

Placement follows the [crate map](../architecture.md#crate-map)
(decided):

| Crate | Matrix code it holds |
|---|---|
| `kyubi-matrix` | Account actors, one `matrix_sdk::Client` each; `build_client`; sync, room list, timelines and send queue streamed as kyubi-owned rows; the key-pool coordinator; device naming; settings-sync account data; keyring access |
| `kyubi-net` | `make_http_client(EgressPermit)`, the only place a `reqwest::Client` is built (architecture boundary 3, decided); `SDK_DEFAULT_USER_AGENT`; the Tor helper supervisor |
| `kyubi-core` | Every decision over plain data, inside `verus!` ([D15][dr]); see [below](#decisions-that-live-in-kyubi-core) |
| `kyubi-feature-api` | `FeatureModule`, `Gate`, the registries; its signatures name `AccountHandle`, `TimelineRow` and `matrix_sdk::Client` (in `ServiceCtx`) |
| `kyubi-feature-*` | One feature or MSC each. Reaches Matrix only through `kyubi-matrix` and `kyubi-feature-api`, never through another module or `kyubi-ui` internals |
| `kyubi-ui` | Views. Sees accounts only through `AccountHandle`, computes the claim set `OpenTimeline` carries |
| `kyubi-e2e-peer` | Dev-only scripted peers; the one sanctioned `matrix_sdk::Client::builder` call outside `build_client` |

kyubi's names for things the skill describes generically:

| Name | What it is | Status and source |
|---|---|---|
| `kyubi_matrix::account::build_client` | The one function that builds a `matrix_sdk::Client`, for onboarding and for the running account. Takes the HTTP client only as a newtype that `kyubi-net` alone constructs, and always calls `.http_client(..)` | proposed; [Building an account's Client](../accounts-and-crypto.md#building-an-accounts-client), [The one HTTP client constructor](../privacy-and-security.md#the-one-http-client-constructor) |
| `kyubi_net::make_http_client(EgressPermit)` | The one `reqwest::Client` constructor | decided (boundary 3); recipe proposed |
| `SDK_DEFAULT_USER_AGENT` | `kyubi-net` constant `"matrix-rust-sdk"` | decided ([D23][dr]) |
| `AccountHandle`, `FakeAccount` | The UI's only view of an account, and its test fake. Commands go to the actor over an mpsc channel; `VectorDiff` streams and status values come back and are drained by a GPUI-side `cx.spawn` loop. No tokio future is awaited on GPUI's executor | [Runtimes and threads](../architecture.md#runtimes-and-threads) |
| `TimelineRow` | The glossary's **row**: kyubi's representation of one timeline item. An item in the room list is an **entry** | [glossary](../architecture.md#glossary) |
| `OpenTimeline`, `StartServices` | Actor commands carrying the claim set the filter is built around, and module service functions | All built 2026-12-03 (`ServiceCtx`, the fact mirrors and `filter::TimelineClaims` live in `kyubi_matrix::account`); [Shape of a feature module](../features-and-mscs.md#shape-of-a-feature-module) |
| `AccountHooks` (`on_ready`, `on_gate_changed`, `on_room_dropped`, `on_removed`) | A module's account hook, run on the main thread | proposed; [Account lifecycle hooks](../features-and-mscs.md#account-lifecycle-hooks) |
| `kyubi-core::egress`, `EgressPermit` | Whether a request may leave and by which route | decided ([D16][dr]); [The egress decision](../privacy-and-security.md#the-egress-decision) |
| `kyubi-core::key_pool::candidates`, `permit`, `show_pooled`, `needs_confirmation`, `download_plan` | Which accounts the pool asks, the `KeyPoolPermit`, strict trust for a pooled result, the confirmation on acting on one, and the backup download | proposed; [The local key pool](../accounts-and-crypto.md#the-local-key-pool), [verification.md, 3](../verification.md#3-key-pool-policy) |
| `kyubi-core::invite::step`, `PendingInvites` | What `Invite`, `RetryInvite` and `InviteWithoutHistory` send, and which failed invites wait for the user (Q70). The actor feeds one `Outcome` for each `Send` | verified, called by the actor since 2026-12-02; [When the history share fails](../accounts-and-crypto.md#when-the-history-share-fails-q70), [verification.md, 24](../verification.md#24-pending-invites) |
| `kyubi-core::key_verification::flow_step`, `permits`, `allowed` | Where a verification flow stands from the SDK's request and SAS states, and which of the five commands it takes there. The actor asks `permits` before every SDK call of a flow; the panel is to ask `allowed` | verified, `flow_step` and `permits` called by the actor since 2026-12-02; [Verification](../accounts-and-crypto.md#verification), [verification.md, 25](../verification.md#25-verification-actions) |
| `kyubi-core::account_state::at_start`, `after_sync`, `after_unknown_token`, `after_stop`, `sync_phase` | The account's state: where it starts, and what a report of the sync service, `SessionChange::UnknownToken` and the actor's shutdown make of it. The actor keeps the state in one `StateCell` and steps it under a lock | verified, called by the actor since 2026-12-05; [States](../accounts-and-crypto.md#states), [Token refresh and server-side sign-out](../accounts-and-crypto.md#token-refresh-and-server-side-sign-out), [verification.md, 18](../verification.md#18-account-state) |
| `kyubi-core::send::send_check`, `receipt_permit`, `SendPermit`, `ReceiptPermit` | Permits for a send and for a receipt or typing notice; a `ReceiptPermit` names its account, room and thread or main timeline ([D61][dr]) | verified 2026-12-04 and called by the actor since 2026-12-05: `send_as` asks `SendSession::check`, which reads what `writing.composer.confirm_send` gave and wraps `send_check` (SA-11, SA-12), and `receipts` asks `receipt_public` and `typing_step` (SA-9, SA-10); `kyubi-ui` gets its receipt permits from `ReceiptWatch::step` (SA-13, SA-14); [verification.md, 9](../verification.md#9-sending-account-checks), [Never sending from the wrong account](../accounts-and-crypto.md#never-sending-from-the-wrong-account), [Types that make bugs uncompilable](../testing-and-automation.md#1-types-that-make-bugs-uncompilable) |
| `resolve(gate, flag, &ServerFacts, ..)` | Gate evaluation in `kyubi-core` | proposed; [The gate](../features-and-mscs.md#the-gate) |
| `kyubi_core::timeline::admits(&EventFacts, &claims)` | Terms 2 and 3 of the composed filter; the path is illustrative | proposed; [Timeline filter composition](../features-and-mscs.md#timeline-filter-composition) |
| `kyubi-matrix/src/key_pool.rs` | The pool coordinator; the only sanctioned call site of `Room::decrypt_event`: `decrypt_for`, a candidate's pooled decryption under a `KeyPoolPermit` ([D46][dr]), and `read_own`, the requesting account's read of its own client under an `OwnReadPermit` (KS-45, [D114][dr]), and `read_quoted`, an account's own fetched message once its key came ([D690][dr]), and `read_indexed`, an account's own message for its index ([D893][dr]) | proposed |
| `kyubi-matrix/src/account/key_export.rs` | The user's own file export and import of one account (D1422), and the only sanctioned call site of `import_room_keys`; it writes the file itself and doesn't call `export_room_keys` | built 2027-01-02 |
| `kyubi_matrix::room::invite_without_history` | The raw `/invite` request after a failed MSC4268 share, when the user chooses it ([Q70][qu], answered) | built 2026-12-02 (M5), called by the actor's `Command::InviteWithoutHistory`; [When the history share fails](../accounts-and-crypto.md#when-the-history-share-fails-q70) |

The conversion from `TimelineItem` to `TimelineRow` has no name in the
design yet. Any name used in code or prose until the design names it
(the old skill used `to_row`) is a placeholder.

## Paths and identifiers

From [On-disk layout](../architecture.md#on-disk-layout) and
[What each account owns](../accounts-and-crypto.md#what-each-account-owns)
(decided by [D4][dr], [D6][dr], [D14][dr]):

- State and crypto stores: `<data>/accounts/<acct-id>/sdk/`. Event-cache
  and media stores: `<cache>/accounts/<acct-id>/`, through the
  `cache_path` argument of `sqlite_store_with_config_and_cache_path`.
  Two accounts never share a directory (skill gotcha 15).
- Store key and serialized session: the OS keyring under the `acct-id`;
  `<data>/keys.enc` where no keyring exists; the session goes to
  `<data>/accounts/<acct-id>/session.enc` when it exceeds Windows
  Credential Manager's limit ([Q37][qt]). The keyring entry holds the
  payload with a kind tag.
- Key pool: nothing on disk. Pooled plaintext lives only in the
  requesting account's actor ([D46][dr]).
- `acct-id` is `acct-` plus a random UUID. Every tracing span of an
  actor carries the `acct-id` and never the MXID ([D22][dr], proposed).
  No MXID, room ID or server name appears in a file, directory, keyring,
  log or span name
  ([AGENTS.md](../../AGENTS.md#rules-that-bind-from-the-first-line-of-code)).
  Local names may say `kyubi` ([D23][dr]).

## Decisions that live in kyubi-core

[D15][dr] (accepted) and its binding rule in AGENTS.md put every
decision computable over plain data in `kyubi-core`. [D18][dr]
(accepted) makes the actor sans-IO: its async code keeps every `.await`,
task, timeout and SDK call, and the logic between two awaits is a step
function. For Matrix code, the decisions are:

| Decision | Core answer | Where designed |
|---|---|---|
| Which local accounts may decrypt for another, whether a pooled result is shown, whether acting on it needs confirmation, the backup download | candidates and a `KeyPoolPermit`; a bool; a bool; a `DownloadPlan` | [The local key pool](../accounts-and-crypto.md#the-local-key-pool) |
| The send-as check, including confirm-before-send | `SendPermit` bound to (account, room) | [Never sending from the wrong account](../accounts-and-crypto.md#never-sending-from-the-wrong-account) |
| Which account may send a receipt or typing notice (focus) | `ReceiptPermit` for the focused panel's account, room and thread or main timeline ([D61][dr]), or none | [No side effects across accounts](../accounts-and-crypto.md#no-side-effects-across-accounts) |
| Gate evaluation, and which identifier the resolved tier sends | a resolution and a type string | [The gate](../features-and-mscs.md#the-gate), [How the tier selects identifiers](../features-and-mscs.md#how-the-tier-selects-identifiers) |
| Whether a notification is shown, its content, deduplication | plain values | [Notifications and unread counts](../accounts-and-crypto.md#notifications-and-unread-counts) |
| The navigator's lists (D38; the merged order and folding are superseded) | an order over entry keys | [verification.md, 14](../verification.md#14-room-list) |
| Start order and per-account delays; jitter for explicit multi-account actions | delays from a seed the shell supplies | [Timing linkage](../accounts-and-crypto.md#timing-linkage-d11) |
| Account state after `UnknownToken` | `after_unknown_token` | [Token refresh and server-side sign-out](../accounts-and-crypto.md#token-refresh-and-server-side-sign-out) |
| Whether a request may leave and by which route; each redirect hop | `EgressPermit`; allow or refuse | [The egress decision](../privacy-and-security.md#the-egress-decision) |
| Which policies an account may have, whether it may start, whether a proxy URL's scheme is acceptable, the harness allowlist | allow or refuse | [Network policies](../privacy-and-security.md#network-policies), [Harness homeservers](../testing-and-automation.md#harness-homeservers-and-the-https-rule) |
| Timeline filter terms 2 and 3; renderer choice for a row; the back-pagination trigger | plain answers | [Timeline filter composition](../features-and-mscs.md#timeline-filter-composition), [Renderer registry](../features-and-mscs.md#renderer-registry), [ui-and-keyboard.md](../ui-and-keyboard.md#the-timeline) |
| Space child union and the power-level check for space edits | plain answers over each actor's reports | [Spaces across accounts](../accounts-and-crypto.md#spaces-across-accounts) |
| Whether to request a server URL preview | allow or refuse | [Matrix leak controls](../privacy-and-security.md#matrix-leak-controls) |

`kyubi-matrix` and `kyubi-net` only gather the inputs (membership,
history visibility, `/versions`, resolved settings), convert them into
core types, call the core and carry out the answer. The permits are
capability tokens: private fields, no public constructor, no `Clone`,
taken by value by the effect path
([verification.md](../verification.md#how-the-shell-uses-the-core)). The
`UnknownToken` step is the model actor step (see
[Worked examples](#worked-examples)). Timeline merging and local-echo
reconciliation in `kyubi-matrix` are the verified-island candidates that
convert SDK types ([D18][dr];
[verification.md](../verification.md#verified-islands)); they load the
`verus` skill and [verus.md](verus.md).

## Building a Client

The recipe is
[Building an account's Client](../accounts-and-crypto.md#building-an-accounts-client)
(proposed). kyubi's value for each "Recommended" row of the skill's
[client-and-sync reference](../../.agents/skills/matrix-sdk/references/client-and-sync.md#building-an-accounts-client)
and
[encryption settings](../../.agents/skills/matrix-sdk/references/encryption.md#settings-fixed-at-build):

| Builder input | kyubi value | Setting key, record |
|---|---|---|
| Homeserver | onboarding: `server_name_or_homeserver_url` with what the user typed, after the core judged the host it contacts first, and the discovered homeserver judged by the core before the client's first request to it (`VersionBuilder::None`, then `/versions`); account stage: `homeserver_url` with the URL resolved at login, which the registry records. Since 2026-12-13 | [Adding an account](../accounts-and-crypto.md#adding-an-account), [D16][dr], [Q14][qt] (onion server names) |
| `respect_login_well_known` | `false`: a login response's `well_known` would move the homeserver to a host the core never judged | [D16][dr] |
| `sliding_sync_version_builder` | `VersionBuilder::Discover`; failure is the account state `Unsupported`. No `/v3/sync` fallback | [D13][dr] (proposed), [Q7][qt] |
| Store | `SqliteStoreConfig::with_low_memory_config(..).key(Some(..))` with the random 32-byte key; never `passphrase` | [D14][dr]; `advanced.storage.store_profile` (`low-memory` default, or `default`), cost unmeasured ([Q33][qt]) |
| `http_client` | the `kyubi-net` client for the account's network policy and egress stage | boundary 3, [D16][dr], [D20][dr], [D23][dr] |
| `handle_refresh_tokens` | on | |
| `with_encryption_settings` | `auto_enable_cross_signing: true`, `auto_enable_backups: true`, `backup_download_strategy: OneShot` (the earlier design's `AfterDecryptionFailure` is replaced); `security.encryption.backup_download = once-and-per-message` adds kyubi's own per-row `download_room_key` (D391) | `security.encryption.backup_download` (`once` default, account); [D46][dr]; [Backups and their download](../accounts-and-crypto.md#backups-and-their-download), [Q122][qt] |
| `with_room_key_recipient_strategy` | from `security.encryption.send_to`: `verified-devices`, **`cross-signed-devices`**, `all-devices` map to `OnlyTrustedDevices`, `IdentityBasedStrategy`, `AllDevices` | `tighten-only`; [Excluding insecure devices (MSC4153)](../accounts-and-crypto.md#excluding-insecure-devices-msc4153) |
| `with_decryption_settings` | from `security.encryption.receive_from`: `cross-signed`, `cross-signed-or-legacy`, **`any-device`** (default since D135) map to `CrossSigned`, `CrossSignedOrLegacy`, `Untrusted` | `tighten-only`; same section |
| `with_enable_share_history_on_invite` | `true` | [D12][dr] (proposed), kept by [D46][dr] |
| `with_event_cache` | on (SDK default, kept) | |
| `with_threading_support` | `Enabled { with_subscriptions }`, with `with_subscriptions` from `messages.threads.subscriptions` at account start; `Disabled` in a build without the threads module | [Threads](../features-and-mscs.md#threads) |
| `media_fetcher` | proposed: kyubi's own, authenticated endpoints only, caches keyed per account; design open | [Q73][qt] |
| `proxy`, `user_agent` on `ClientBuilder` | never called; both are on the clippy `disallowed-methods` list | [Enforcement](../privacy-and-security.md#the-one-http-client-constructor) |

- Only `build_client` builds a `matrix_sdk::Client` (proposed). It and
  `kyubi_net::make_http_client` are the only two shipping functions with
  `#[expect(clippy::disallowed_methods, reason = "...")]` for the
  client-constructor entries
  ([The one HTTP client constructor](../privacy-and-security.md#the-one-http-client-constructor)).
- The recipient strategy, decryption settings and threading support are
  builder inputs only. A change to `security.encryption.send_to` or
  `security.encryption.receive_from` restarts the account actor with a
  rebuilt `Client` from the same store
  ([Building an account's Client](../accounts-and-crypto.md#building-an-accounts-client)),
  and a network-policy change rebuilds the `Client`
  ([Network policies](../privacy-and-security.md#network-policies)). A
  changed `advanced.storage.store_profile` takes effect at the actor's
  next restart. `messages.threads.subscriptions` is read at account
  start ([Threads](../features-and-mscs.md#threads)); restarting the
  actor when it changes is proposed, not designed. As built
  (2026-12-12), `security.encryption.receive_from` is read at account
  start too: `main.rs`'s `restore_inputs` resolves it in each registry
  account's own context into `ClientSettings::receive_from`, and a new
  login takes its profile's value through `Manager::with_profile`.
  `security.encryption.send_to` takes the same path since 2026-12-21
  (D135): `ClientSettings::send_to`, and `SendTo::strategy` into
  `with_room_key_recipient_strategy`. The restart on a change is not
  built for either (TODO.md).
- After every `build()`, the privacy defaults below run before
  `SyncService::start`.

## Onboarding, login and sessions

[Adding an account](../accounts-and-crypto.md#adding-an-account)
(proposed) gives the steps;
[Login without leaving Tor](../privacy-and-security.md#login-without-leaving-tor)
and [Network policies](../privacy-and-security.md#network-policies) give
the routes. What an implementer must carry:

- **Policy first.** The network policy is chosen before any request.
  Discovery runs on submit, never per keystroke, through `build_client`
  with the onboarding-stage `kyubi-net` client: under `tor` and
  `tor-external` a throwaway slot. After login the actor rebuilds the
  `Client` on the account's own slot, restores the session, and
  `kyubi-net` removes the throwaway slot with `remove_client`. Discovery
  and login are inventory row 2
  ([The inventory](../privacy-and-security.md#the-inventory)). The
  `m.identity_server`, `m.tile_server` and `m.integrations` keys
  discovery returns are never acted on automatically.
- **Server check.** `ClientBuildError::SlidingSyncVersion` becomes the
  account state `Unsupported`
  ([States](../accounts-and-crypto.md#states)) before the user types
  credentials ([D13][dr]).
- **Device names ([D23][dr], accepted).** Password and SSO logins never
  call `.initial_device_display_name(..)` unless the user typed a name,
  or picked one from the verified generator in `kyubi-core`, after the
  spec's warning; the setting is `accounts.names.device` (account scope,
  default none). Dehydrated devices get `None`. Never send `""`. After
  OAuth, D23 has kyubi clear a server-derived name where the server
  allows it; whether any server does is [Q12][qt], so write no clearing
  call until Q12 is answered
  ([Matrix leak controls](../privacy-and-security.md#matrix-leak-controls)).
  The device-name path is inventory row 41.
- **OAuth.** `ClientMetadata` is the minimum the server accepts: no
  `client_name`, never `logo_uri`, `policy_uri` or `tos_uri` only if a
  server requires one; the required `client_uri` is the residual
  fingerprint, inventory row 40: `login::CLIENT_URI`, a page on GitHub
  Pages ([D311][dr]; [D23][dr];
  [OAuth client metadata](../privacy-and-security.md#oauth-client-metadata),
  where keeping the metadata byte-identical across installs is
  proposed). For `tor` and `tor-external` accounts kyubi never opens the
  system browser itself: it offers QR login, or shows the URL to copy or
  scan and accepts the redirect pasted back into `finish_login` (built
  2026-12-22, `account/login.rs`, but for QR). OAuth is taken only where
  the server offers no single sign-on, and after the user agreed (AA-11,
  `browser_method`). The device authorization grant has a public call
  since 0.21.0, `OAuth::login_with_device_code`, which kyubi does not
  use yet ([Q64][qw]).
- **One request per login (2026-12-22, read in 0.20.1).**
  `matrix_auth().login_username(..)` and its siblings retry a failed
  `/login` up to three times and report the last answer, so a refusal
  does not say that no device was made. `account/login.rs` sends
  `/login` itself, once, and hands the answer to `restore_session`.
- **The way back from a browser (2026-12-22, read in 0.20.1).** Don't
  use `utils::local_server`: it ends with the first request it hears,
  which any local user can send, and frees its port for them to take.
  `kyubi_net::LoopbackListener` keeps the port, takes it from the same
  range, and answers with a sentence that names no program.
- **OAuth requests have no time limit (2026-12-22, read in 0.20.1).**
  `oauth()` sends registration, tokens, refresh and revocation through
  the bare reqwest client, without `RequestConfig`. Put a timeout around
  every call: `login.rs`'s `PAGE_LIMIT`, `adding.rs`'s `ANSWER_LIMIT`
  and the actor's `SIGN_OUT_LIMIT` are those. `finish_login` also asks
  `whoami` after the tokens are set, and retries it for minutes. And
  `login(..).build()` fetches the server's metadata again after
  `cached_server_metadata()`, so judge it after the build as well.
- **Persist.** On login and on every `SessionChange::TokensRefreshed`,
  write `Client::session()` to the keyring under the `acct-id` (or
  `session.enc`), then the registry entry.
- **Sign-out.** On `SessionChange::UnknownToken` the next state is
  `after_unknown_token`'s answer, never the actor's choice
  ([worked example 1](#1-unknowntoken-to-the-next-account-state)).
- **Offline restore** ([Q71][qt], answered by a test 2026-12-07; D73,
  proposed). A restore builds with `Versions::Stored`: `build_client`
  passes `VersionBuilder::None` to the builder, then reads
  `Client::supported_versions()`, which answers from the account's state
  store when the SDK cached `/versions` there after a request with the
  account's token (matrix-sdk 0.20.0 `client/mod.rs` L2643-L2735), and
  sets the version `VersionBuilder::Discover.build` chooses from it with
  `set_sliding_sync_version`. The registry holds no version. Login and
  the onboarding client keep `Versions::Discover`.

## Privacy defaults and their settings

The defaults are in
[Matrix leak controls](../privacy-and-security.md#matrix-leak-controls)
and the [Defaults](../privacy-and-security.md#defaults) table; the call
order below is proposed.

| SDK call | kyubi rule | Setting (scope, default) |
|---|---|---|
| `client.set_presence(PresenceState::Offline, None, false)` | after every `build()`, before `SyncService::start`, unless the setting is on | `privacy.presence.publish` (account, `false`) |
| `mark_as_read` / `send_single_receipt` | `ReceiptType::ReadPrivate`, `Read` where the setting resolves to `public` for (account, room), and no call at all where it is `none` or cannot be read ([D522][dr]): `account/own_reads.rs` keeps the read then; sent only under a `ReceiptPermit` for the focused panel's account ([D11][dr], proposed). `kyubi-ui` passes focus, composer and tail state to the core and sends only what it allows ([Focus rules](../ui-and-keyboard.md#focus-rules)); the actor never compares focus itself | `privacy.activity.read_receipts` (room, `private`) |
| `typing_notice` | only when the setting is on, and then only under a `ReceiptPermit` | `privacy.activity.typing_notices` (room, `false`) |
| `Media::get_media_preview` | one call site, the gated server-preview path; never in encrypted rooms, whatever the setting | `privacy.url_previews.server` (room, `false`) |
| media and avatars | only through the account's own `Client`, on authenticated endpoints, never `?access_token=`; bytes reach GPUI as `ImageSource::Image` or `Render`, never a URL; GPUI's HTTP client stays `NullHttpClient` | `privacy.media.autoload` (room, `joined`) |
| recovery key display | shown once with the clipboard protections, never stored | `privacy.clipboard.mark_messages`, `privacy.clipboard.secret_clear_secs` ([Clipboard](../privacy-and-security.md#clipboard)) |

No action fans out to several accounts at the same moment: sync starts,
`/versions` fetches, space hierarchies and receipts each go through one
account at a time ([D11][dr], proposed). D23 accepts that these defaults
make kyubi stand out among SDK clients; privacy wins there
([Behaviour](../privacy-and-security.md#behaviour)).

## Sync, room list and send queue

- **Startup**
  ([Restoring at startup](../accounts-and-crypto.md#restoring-at-startup),
  proposed). `kyubi-core` computes the start order and each account's
  delay from a seed `kyubi` draws and
  `privacy.timing.startup_delay_max_secs` (default 30); the actor only
  waits. Then: keyring, `build_client`, `restore_session` once, privacy
  defaults, `SyncService` and `RoomListService`. A newly added account
  starts at once. Built 2026-12-07 (`Manager::restore`, since 2026-12-19
  `Manager::restore_listing`, which hands over the registry rows before
  any key is read so a saved layout restores at once): the keyring is
  read when the window opens, before the delays, and each account's
  handle takes commands from then on, served once its actor runs.
- **Room list completeness.** In matrix-sdk-ui 0.20.0
  `RoomListService::sliding_sync()` is test-only and the list's own
  loading state is private, so kyubi judges a room list complete for a
  saved layout's restore by the service running and the store holding
  the server's count of rooms (D110,
  [Persistence](../ui-and-keyboard.md#persistence), checked against the
  locked source 2026-12-19).
- **Offline.** `SyncService`'s offline mode brings every account back
  within about a second, which D11 treats as a linkage signal, so kyubi
  does not use it ([Q72][qt], answered 2026-12-07). Restarting an actor
  after its own delay is not built (TODO.md, timed delays).
- **Spans.** The `SyncService` span, like every actor span, carries the
  `acct-id` only.
- **Room list** (the navigator,
  [D38](../architecture.md#decision-records), 2026-12-01). Each
  account's stream stays separate in `kyubi-matrix`, tagged with its
  `acct-id`; the navigator shows one account's rooms, or every account's
  rooms with each entry marked by its account, never folded. Unread, DM,
  favourite and name filters are the SDK's room-list filters, run per
  account before the merge. A space tab's rooms come from one SDK
  room-list filter that the account's actor sets on its own room list
  (built 2026-12-05): a closure that converts each room into the core's
  `RoomFacts` and asks `kyubi_core::room_list::tab_lists`, over that
  account's `SpaceFilter`s converted into the core's `SpaceList`s, set
  again when the tab or the space graph changes
  ([Spaces](../features-and-mscs.md#spaces),
  [Navigator](../ui-and-keyboard.md#navigator)).
- **Send queue.** The send path takes the `SendPermit` by value. When a
  room's queue disables itself (skill gotcha 13), the actor switches
  every room's on again with `SendQueue::set_enabled(true)`, when
  `kyubi_core::send_queue` says so (D320, built 2026-12-22,
  `account/actor/resend.rs`): on a step into `Syncing`, or after its own
  growing delay. It listens to `SendQueue::subscribe` alone, a broadcast
  of 32 updates in 0.20.1, so a `Lagged` counts as a possible failure.
  `set_enabled(true)` also starts the queues of rooms with requests an
  earlier run left, so the first call of a run waits until the room list
  is complete (`account::saved::list_complete`). Nothing else in kyubi
  starts them but opening their room. Call `set_enabled(false)` only as
  an actor ends: nothing would switch it on for a room opened later.

## Timelines, threads and spaces

- **Opening.** The UI sends `OpenTimeline { room, claims }` (built
  2026-12-03). The actor builds the timeline with `TimelineBuilder` and
  every option set explicitly, and the filter with
  `account::filter::compose` around the claim set `kyubi-core` computed
  for the room
  ([Timeline filter composition](../features-and-mscs.md#timeline-filter-composition)):
  `default_event_filter` OR the core's `admits` over the event's kind
  and type string. The filter is fixed at build, so when the active
  modules change, `kyubi-ui` sends `OpenTimeline` with a new claim set
  and the actor builds the timeline again, its rows under new keys. Its
  forwarding task asks `Keys::carry` which key each event's row had
  before and sends the pairs with the batch, by which `kyubi-ui` keeps a
  panel's selection, row references and scroll position (2026-12-13).
  The cost is [Q47][qt], measured 2026-12-14
  (`tests/actor_timelines.rs`): in every local run the rebuilt timeline
  started with the room's last chunk alone, and its fill and later pages
  read the SQLite event-cache store without a `/messages` request. The
  shrink to that chunk is not guaranteed: dropping the old timeline's
  event-cache subscriber only sends a message to a background task,
  which shrinks if no subscriber is there when it runs
  (`event_cache/caches/subscriber.rs`, `Drop for Subscriber`). The new
  timeline, or any other live subscriber of the room's cache such as a
  thread timeline, keeps every row in memory, and the rebuild then
  starts with all of them.
- **Focus.** Main timeline:
  `TimelineFocus::Live { hide_threaded_events }`, `true` when the
  threads module is active for the context. Thread panel:
  `TimelineFocus::Thread { thread_id }`, a panel of view *thread* hosted
  in `kyubi-ui` and placed at the timeline's thread place
  ([Threads](../features-and-mscs.md#threads)). On a thread focus,
  `Timeline::paginate_backwards` runs one round of the thread event
  cache's pagination (matrix-sdk-ui 0.20.0, `timeline/pagination.rs`),
  and after a limited sync a round can add nothing: the cache then holds
  only its last chunk, and the round fills the gap before it with events
  the store already holds, which it drops as duplicates along with the
  gap. The actor's open therefore pages through
  `EventCache::thread(..)`'s `ThreadPagination::run_backwards_until`,
  which runs rounds until the thread's start or the count (checked
  2026-12-14;
  `threads::a_thread_reopened_after_a_sync_gap_names_its_root_again`).
- **Rows.** The UI never sees a `TimelineItem`. The actor converts each
  item into a `TimelineRow` in `kyubi-matrix` (a boundary conversion)
  and forwards `VectorDiff<TimelineRow>`. The row's fields are in
  [What the timeline stream carries](../ui-and-keyboard.md#what-the-timeline-stream-carries).
  For custom and unknown events the actor copies `original_json()` or
  `latest_json()` into the row; whether that is the decrypted event for
  encrypted items is [Q48][qt]. Choosing a renderer for a row is the
  core's
  ([Renderer registry](../features-and-mscs.md#renderer-registry));
  applying diffs to a `ListState` is the `gpui` skill's.
- **Pagination** goes only through the panel's own account ([D11][dr]).
  When to request a page is the core's back-pagination trigger over row
  IDs, the visible range and whether a request is in flight.
- **Sends, edits, replies, reactions and redactions** run only with the
  `SendPermit` for that (account, room), and relations only within one
  context.
- **Receipts** sent follow the table in
  [Privacy defaults](#privacy-defaults-and-their-settings). Other
  people's are tracked in room and thread timelines with
  `TimelineReadReceiptTracking::MessageLikeEvents` ([D185][dr]); event
  panels and the pinned list track none. Tracking sends nothing. Read at
  0.20.1 on 2026-12-21 and pinned by `tests/readers.rs`:
  - The event cache sorts receipts by thread before a timeline sees them
    (`EphemeralEvents::from_sync`), so kyubi filters none.
  - A user's own event counts as their receipt, also where the timeline
    hides it, and nothing tells the two apart.
  - `Room::room_member_updates_sender` says which members changed, and
    when the whole list was read. Since 0.21.0 it does so under sliding
    sync too, for a changed name or avatar as well. `account/readers.rs`
    follows it on a task of its own, since the channel holds ten.
  - The store takes members from a sliding sync's `required_state`,
    never from its `timeline`.
- **Typing notices** of others come from
  `Room::subscribe_to_typing_notifications`, which leaves the account
  out and gives the whole list each time ([D186][dr]). The handler goes
  with its guard.
- **Spaces** ([Spaces](../features-and-mscs.md#spaces),
  [Spaces across accounts](../accounts-and-crypto.md#spaces-across-accounts)).
  Only the panel's own account pages a hierarchy; never page one space
  through several accounts. The union of children and the power-level
  check for edits are core decisions over what each actor reports. Built
  2026-12-03 in `kyubi_matrix::account::spaces`: one
  `SpaceRoomList::new(client, space_id)` per open browser, paged only by
  `Hierarchies::page`, which takes the core's `HierarchyPermit` by
  value; joins call `join_room_by_id_or_alias` with the child's `via`
  servers. `SpaceRoomList` asks for `max_depth` 1 and no `limit`, so the
  server picks the page size.

## Encryption and key sharing

[Encryption per account](../accounts-and-crypto.md#encryption-per-account)
decides. Each account is its own cryptographic identity, and no key is
copied between accounts. Another account of the same profile may decrypt
for it locally (the key pool, [D46][dr]); MSC4268 on invite is the one
route by which keys reach another account.

- **Settings** are in [Building a Client](#building-a-client).
  `security.encryption.send_to` and `security.encryption.receive_from`
  are `tighten-only` along their safety order.
- **Cross-signing.** Adding a second account leaves the first's
  cross-signing status and backup version unchanged
  ([Cross-signing bootstrap](../accounts-and-crypto.md#cross-signing-bootstrap)).
- **Verification**
  ([Verification](../accounts-and-crypto.md#verification), proposed). An
  incoming request for account A opens a verification panel in A's
  context with A's marker in its title, never a dialog that could be
  read as B's. Driving SAS on both sides between two local accounts is a
  separate design, off by default
  ([Cross-verifying own accounts](../accounts-and-crypto.md#cross-verifying-own-accounts-optional-off)).
  Another user is verified in a DM room (built 2026-12-02).
  `RequestVerification` fetches the identity with
  `request_user_identity`, then calls `request_verification`. The actor
  holds the DM's room subscription while the flow runs, and that
  subscription set belongs to the actor alone. A room timeline that
  needs a subscription has to share that set, because
  `set_room_subscriptions` replaces it. Built 2026-12-03:
  `subscribe_rooms` is the set's one writer, with the flows' rooms and
  the room of every open live timeline; the pins module needs the latter
  for `m.room.pinned_events`. In 0.20.1 only a sliding sync with the
  encryption extension sends the SDK's queued encryption requests, and
  only a message that decrypts while its sync response is handled
  reaches a verification: `AccountSync::send_replies` and `read_again`
  close both gaps with one short sync ([D394][dr]). A new kind of flow
  over room messages needs them too.
- **Shields** ([Shields](../accounts-and-crypto.md#shields), proposed).
  `get_shield(strict)` takes `strict` from
  `security.encryption.strict_shields` (account, `false`,
  `tighten-only`); the actor stores the shield state in the
  `TimelineRow`. kyubi's shared-key badge sits beside the shield and
  never replaces or downgrades it. A pooled row's shield is computed
  from the decrypting account's `EncryptionInfo` with
  `VerificationState::to_shield_state_strict` or `_lax`.
- **MSC4268 on invite**
  ([Route 1](../accounts-and-crypto.md#route-1-msc4268-history-sharing-on-invite),
  [D12][dr], kept by [D46][dr]). A failed share aborts the invite; the
  actor reports it as an invite failure with its cause, and the UI
  offers retry or an invite without history, which is the raw `/invite`
  request through `Client::send` followed by `mark_members_missing`
  ([Q70][qu], answered 2026-12-02). Route 1's requests are inventory
  rows 31 to 36.
- **Route 2, the local key pool**
  ([The local key pool](../accounts-and-crypto.md#the-local-key-pool),
  [D46][dr]). The pool coordinator in `kyubi-matrix` asks
  `kyubi-core::key_pool::candidates` which accounts of the requesting
  account's profile to ask, in order, and nothing in `kyubi-matrix`
  decides that. For each candidate, that account's actor runs
  `client.get_room(room_id)`, then
  `room.get_encryption_info(session_id, sender)`, and only when that
  returns `Some` calls `room.decrypt_event(&raw, None)` under a
  `KeyPoolPermit`. The pre-check keeps a missing session from queuing an
  `m.room_key_request` (`automatic-room-key-forwarding`, a default
  feature); the later-index case is [Q121][qu]. `decrypt_event` applies
  the decrypting client's own trust requirement, so the core's
  `show_pooled` applies the requesting account's ([Q10][qt]). The
  coordinator watches every account's `room_keys_received_stream` to ask
  again ([Q34][qt]). The plaintext stays in memory; no key moves, so
  [Q9][qt], [Q15][qw] and [Q61][qw] no longer arise.
- **Never over Matrix.** Keys never move between own accounts by
  to-device messages, key requests or `m.forwarded_room_key`
  ([D46][dr]).
- **Tor accounts.** The pool sends nothing, so it applies whatever the
  network policy; accounts the user wants unlinked even locally belong
  in different profiles, which never pool ([D37][dr]).

## Custom events and feature modules

[features-and-mscs.md](../features-and-mscs.md) decides, and
[Adding a module](../features-and-mscs.md#adding-a-module) is the
checklist to follow for a new module.

- **Boundary.** A module reaches Matrix only through `kyubi-matrix` and
  `kyubi-feature-api`. The actor never sees a module; it receives a
  claim set in `OpenTimeline` and futures in `StartServices`. A module
  registers its event handlers in its `AccountHooks::on_ready` for each
  account it is active on (proposed).
- **Identifiers** ([Event types](../features-and-mscs.md#event-types)).
  The type string a send uses is the one `kyubi-core` chose for the
  resolved tier
  ([How the tier selects identifiers](../features-and-mscs.md#how-the-tier-selects-identifiers)).
  By default kyubi sends no kyubi-specific event type, account-data type
  or unstable identifier; a feature that needs one is off by default and
  says in the UI, when turned on, that the homeserver will learn the
  client's name ([D23][dr]). Settings sync
  (`accounts.connection.settings_sync`, default `false`) is the current
  case, and is not built until kyubi has a domain ([Q18][qu],
  [D39][dr]).
- **Sending** goes through `kyubi-matrix`, whose send path takes the
  `SendPermit` by value. Custom types use
  `RoomSendQueue::send_raw(content, event_type)` (skill gotcha 12).
  Never use to-device between two local accounts.
- **Receiving.** Renderers see rows, never SDK items. matrix-sdk-ui
  aggregates only unstable polls, so the polls module sends unstable
  identifiers and aggregates stable responses itself ([Q63][qw]); it
  fills the reactions of `Other` items too, remote ones and their
  redactions ([Q49][qt], tested 2026-12-14); custom-type edits are
  hidden at the renderer stage
  ([Limits of the module path](../features-and-mscs.md#limits-of-the-module-path)).
  MatrixRTC types missing from ruma are [Q65][qw].
- **Gate.** The actor gathers `/versions`, `unstable_features` and
  `/capabilities`, converts them into `ServerFacts` and calls `resolve`;
  tier order and re-evaluation triggers are in
  [The gate](../features-and-mscs.md#the-gate). Never fetch `/versions`
  for several accounts at the same moment ([D11][dr]).
- **Features.** matrix-sdk's own opt-ins are enabled in `kyubi`'s
  manifest only when a module in the default set needs them. ruma
  `unstable-*` features are per module
  ([ruma unstable features versus runtime gating](../features-and-mscs.md#ruma-unstable-features-versus-runtime-gating)).
  Leave `ruma_unstable_exhaustive_types` unset.

## Transport and Tor

[Tor](../privacy-and-security.md#tor) in privacy-and-security.md decides
([D5][dr], [D6][dr], [D20][dr], [D23][dr], all accepted). kyubi's policy
names for the skill's four
[network policy](../../.agents/skills/matrix-sdk/references/transport-and-tor.md#network-policies)
rows:

| Skill row | kyubi policy | Route |
|---|---|---|
| Tor through a bundled helper | `tor` | `socks5h://<user>:<pass>@127.0.0.1:<port>` to `kyubi-tor` |
| Tor the user runs | `tor-external` | `socks5h://<user>:<pass>@<host>:<port>` |
| User's proxy | `proxy` | the URL the user entered: `http`, `https` or `socks5h` |
| Direct | `direct` | `.no_proxy()` |

The policy lives in `accounts.enc` (`network.policy`,
`network.tor.external_socks`, `network.proxy.url`, provisional names),
not in a settings scope; `network.connections.default_policy` only
preselects onboarding.

- **Constructor.** Every client gets
  `.user_agent(SDK_DEFAULT_USER_AGENT)`, TLS 1.2 minimum,
  `.referer(false)`, a custom redirect policy whose hop decision is the
  core's (proposed), and exactly one `Proxy::all` or `.no_proxy()`;
  `tor`, `tor-external` and `proxy` verify against locally loaded roots
  alone ([Q76][qt], proposed). Recipe:
  [The one HTTP client constructor](../privacy-and-security.md#the-one-http-client-constructor).
- **No implicit configuration** ([D20][dr]). Never call
  `ClientBuilder::proxy`; never read a proxy from the environment or the
  OS. `TOR_SOCKS_HOST` and similar may pre-fill onboarding, never change
  a running account. A "use the OS proxy" option is not in the first
  release.
- **Policy check.** The shell splits each URL into scheme and host with
  a URL library and passes plain data to the core; `kyubi-net` never
  re-checks the rules. A `.onion` homeserver can only have `tor` or
  `tor-external`
  ([Fail-closed rules](../privacy-and-security.md#fail-closed-rules),
  rule 4). Against an onion homeserver, the versions check and password
  login work end to end through the helper (tested 2026-12-02, on a
  private and on the public Tor network); `.well-known` discovery over
  an onion server name is still open ([Q14][qt]).
- **Helper credentials**
  ([The kyubi-tor helper](../privacy-and-security.md#the-kyubi-tor-helper)).
  Per account, a random 64-bit slot ID and 128-bit username and
  password, 32 hex characters each, sent to the helper in
  `add_client {slot, user, pass, kind}` over stdin, never in arguments
  or environment. `kyubi-tor` maps each pair to that account's
  `TorClient::isolated_client()` ([D6][dr]). Hex needs no
  percent-encoding in the URL (proposed). The host is the literal
  `127.0.0.1`.
- **Rebuilding.** When the helper's port changes, the account's reqwest
  client and `Client` are rebuilt, or held behind the connect gate (rule
  7 of
  [Fail-closed rules](../privacy-and-security.md#fail-closed-rules),
  proposed). *Built (M4, 2026-12-02):* the gate, tied to the port the
  client was built for, so an old client stays shut after a port change;
  `kyubi_net::tor::TorLease::access` gives the gate and endpoint for a
  new one. Rebuilding itself is not built (TODO.md).
- **Timeouts** ([Q41][qt]: per-request timeouts answered 2026-11-30, the
  Tor values open). Set `connect_timeout` and `read_timeout` on the
  reqwest builder, long enough for circuit building; do not set a
  client-wide `.timeout(..)`, because the SDK sets per-request totals
  and media downloads use `Duration::MAX` (proposed). The Tor values are
  not chosen.
- **Outside the SDK.** The OAuth or SSO browser hop, calls and any
  webview bypass the proxy; they are disabled or replaced for Tor
  accounts. Each is a path in the
  [egress inventory](../privacy-and-security.md#the-inventory). Anything
  that contacts a host other than the account's own homeserver passes
  the
  [third-party egress review](../privacy-and-security.md#third-party-egress-review)
  before merge ([D16][dr]; AGENTS.md).

## Tests

Tiers are in [Tiers](../testing-and-automation.md#tiers) (proposed): T0
`MatrixMockServer` in-process, T1a a throwaway tuwunel homeserver with
kyubi's real constructors and no window, T1b with a live window, T2
OAuth against tuwunel's built-in OAuth server and then Synapse with MAS.

- **Actor tests**
  ([Mock homeserver through kyubi's own constructor](../testing-and-automation.md#mock-homeserver-through-kyubis-own-constructor),
  proposed) are `#[tokio::test]` in `kyubi-matrix`. They build the
  `Client` with `kyubi_net::make_http_client` and `build_client`,
  network policy `direct`, pointed at `mock.uri()`, and mount
  `mock_versions().with_simplified_sliding_sync()`, `mock_who_am_i()`
  and the sliding-sync mock. The core's harness allowlist names that
  URL, so the `.onion`-only `http://` rule admits it
  ([Harness homeservers and the `https` rule](../testing-and-automation.md#harness-homeservers-and-the-https-rule),
  [Q74][qt]). Never weaken the rule itself to make a test pass.
- **`MockClientBuilder`** is only for SDK behaviour in isolation, such
  as checking what an SDK call sends before kyubi relies on it, and for
  the T0 E2EE scenarios, because the encryption mocks know only tokens
  that `client_builder_for_crypto_end_to_end` registered. Passing
  kyubi's settings through `on_builder` still skips `build_client`, so
  it never stands in for an actor test. The same E2EE scenarios run
  through `build_client` in T1a. Restoring the registered token into a
  `build_client` client closes the gap ([Q99][qt], answered 2026-11-30),
  so the T0 scenarios can move to kyubi's constructor
  ([E2EE scenarios](../testing-and-automation.md#e2ee-scenarios)).
- **Fixtures** use synthetic identifiers on reserved domains, never a
  real account. In automation sessions (a development build that
  `kyubi-ctl launch --fixture <name>` starts on an isolated data root,
  [D25][dr], [D26][dr]) credentials live in the fixture store inside
  that root, never the OS keyring, and the core's account-start decision
  refuses every homeserver not on the harness allowlist. Both exist only
  in development builds under a data-root override that carries a
  harness file; a release build started with `--data-root` passes the
  empty list
  ([Gating: dev builds only](../testing-and-automation.md#gating-dev-builds-only)).
- **View tests** use `FakeAccount` behind `AccountHandle` and never a
  real `Client`
  ([GPUI view tests](../testing-and-automation.md#4-gpui-view-tests)).

Actor tests to keep (proposed; carried over from the skill before it
became project-neutral, not yet in a design document), all
`#[tokio::test]` in `kyubi-matrix` through `build_client`:

| Test | Asserts |
|---|---|
| server without either MSC4186 flag | `ClientBuildError::SlidingSyncVersion` yields `Unsupported` |
| presence after build | after build and restore, the first sliding-sync request carries `set_presence: offline` |
| two accounts in one process | adding the second leaves the first's cross-signing status and backup version unchanged |
| session changes | `TokensRefreshed` rewrites the keyring entry; `UnknownToken` passes `soft_logout` and the current state to `after_unknown_token` and publishes its answer, stopping sync and send |
| a feature module's event type, one test per tier | `mock_versions()` with `.with_versions(..)` and `.with_feature(name, bool)`: the actor gathered the right `ServerFacts`, the type string sent is the tier's, and both stable and unstable names are received |
| a custom event end to end | it reaches the module's renderer through the composed filter as a `TimelineRow`, and renders through the generic fallback when the module's flag is off |

Module tests also round-trip each event's serde shape against the MSC's
example JSON; the tier choice itself is covered by the core's proofs and
unit tests over plain `ServerFacts`.

Transport and wire tests are designed in
[layer 11, the network-leak harness](../testing-and-automation.md#11-the-network-leak-harness),
and
[layer 12, what kyubi presents on the wire](../testing-and-automation.md#12-what-kyubi-presents-on-the-wire)
(proposed). They include:

- `tor_policy_never_connects_directly` in `kyubi-net`
  ([Fail-closed rules](../privacy-and-security.md#fail-closed-rules),
  rule 6), extended by the leak harness to the whole account actor at
  `http://hs.test` through a fake SOCKS5 recorder: every CONNECT uses
  the domain address type, two accounts never present the same SOCKS
  username, an onboarding attempt uses a username no account uses, and
  the plain listener, a hostile-environment listener (`ALL_PROXY`,
  `HTTPS_PROXY`, `HTTP_PROXY`, `NO_PROXY`, `TOR_SOCKS_HOST`) and a
  panicking resolver see nothing;
- the header set, ClientHello (JA4) and minimal OAuth registration
  against golden snapshots; no `initial_device_display_name` key at
  password or SSO login; no `kyubi` in any request other than the OAuth
  registration;
- `SDK_DEFAULT_USER_AGENT` against the literal in the pinned SDK source,
  and byte-identical User-Agents from `build_client` and the
  scripted-peer constructor, in `kyubi-e2e`.

One transport test from the old skill is not in layer 11 or 12
(proposed): a media endpoint answering 307 to a second host gets a
second request with no `Authorization` header, and for a Tor client that
request goes through the fake SOCKS server.

The `kyubi-core` decisions (egress, key pool, send-as, gate, account
state) are covered by their proofs
([verification.md](../verification.md)); the shell tests above check
only that each answer is carried out.

## Worked examples

### 1. `UnknownToken` to the next account state

1. The actor's session-change task receives
   `SessionChange::UnknownToken(data)` from
   `client.subscribe_to_session_changes()`.
2. It converts the SDK value into the plain flag `data.soft_logout`.
3. It calls
   `kyubi_core::account_state::after_unknown_token(current, soft_logout)`.
   The answer is `SoftLoggedOut` exactly when `soft_logout` is true and
   `current` is not `SignedOut`, and `SignedOut` otherwise.
4. It stops its sync and send paths and publishes the returned state on
   its status stream. Panels stay readable from the local store.

As built (2026-12-05): the actor's `StateCell::token_rejected` does
steps 2 and 3 and publishes the answer, with the state read, asked about
and replaced under one lock, since the sync task steps the same state
with `after_sync`. Stopping the send path by the state is not built.

No `match` in the actor chooses between the two states; that would be a
decision in an `async fn` ([D15][dr], [D18][dr]). Design:
[Token refresh and server-side sign-out](../accounts-and-crypto.md#token-refresh-and-server-side-sign-out).

### 2. A read receipt from the focused panel

1. The timeline panel of (A, R) reaches the latest event while focused.
2. `kyubi-ui` asks the core which account may send a receipt, over the
   focus, composer and tail state
   ([Focus rules](../ui-and-keyboard.md#focus-rules)). The core returns
   a `ReceiptPermit` for A, or nothing.
3. With the permit, the UI sends the receipt command through A's
   `AccountHandle`. A's actor takes `privacy.activity.read_receipts` as
   resolved for (A, R) and calls the SDK with
   `ReceiptType::ReadPrivate`, or `Read` only when the setting resolves
   to `public`, consuming the permit. Where it is `none`, the actor
   keeps the read in the account's store instead ([D522][dr]).
4. B, which shares R, sends nothing
   ([No side effects across accounts](../accounts-and-crypto.md#no-side-effects-across-accounts)).

The flow is proposed. The decision in step 2 is
`kyubi_core::send::receipt_permit`
([verification.md, 9](../verification.md#9-sending-account-checks),
verified 2026-12-04): `kyubi-ui` passes the focused panel's context, its
thread or the main timeline included ([D61][dr]), with the composer,
draft, tail and window flags. Nothing calls it yet; the wiring is in
[TODO.md](../../TODO.md).

### 3. An actor test through kyubi's constructor

1. Start `MatrixMockServer`; mount `/versions` with simplified sliding
   sync, `who_am_i` and the sliding-sync mock.
2. Build the harness allowlist with `mock.uri()`'s scheme, host and
   port, and pass it to the core's account-start decision.
3. Build the HTTP client with `kyubi_net::make_http_client` for a
   `direct` account, then the `Client` with
   `kyubi_matrix::account::build_client` at `mock.uri()`, with synthetic
   identifiers such as `@alice:example.org`.
4. Drive the actor through its commands and assert on its streams of
   `TimelineRow` diffs and status values.

### 4. A pooled decryption for B by A

The sequence is
[Which accounts are asked](../accounts-and-crypto.md#which-accounts-are-asked)
(proposed); no actor touches another account's `Client`.

1. B's actor converts an undecryptable timeline item to a waiting row
   and tells the pool coordinator in `kyubi-matrix` the room, session ID
   and sender, with the raw event from
   `EventTimelineItem::original_json()`.
2. The coordinator builds the profile's facts and asks
   `kyubi_core::key_pool::candidates`; for each candidate in turn it
   asks `permit` for a `KeyPoolPermit` and sends it, with the raw event,
   to that account's actor.
3. A's actor runs `get_room`, `get_encryption_info` and, only when A
   holds the session, `decrypt_event` on its own client, and returns the
   decrypted event with its `EncryptionInfo`. It downloads nothing from
   its backup ([KS-25](../verification.md#3-key-pool-policy)).
4. The coordinator asks `show_pooled` with both accounts' resolved
   `security.encryption.receive_from` and the reported verification
   state, and hands B's actor the plaintext, which B's actor holds in
   memory and shows under the shared-key badge.

`Room::decrypt_event` is called only in `kyubi-matrix/src/key_pool.rs`,
the proposed sanctioned site for its clippy entry
([The one HTTP client constructor](../privacy-and-security.md#the-one-http-client-constructor)):
in `decrypt_for` for step 3, and in `read_own`, where the requesting
account reads its own client again about a row it pools, under an
`OwnReadPermit` from the core's `own_read` (KS-45, [D114][dr]). That
read is how the pool learns the account's current answer for the row:
matrix-sdk 0.20.0's event cache keeps the reason of its first failed
attempt and does not read an event-focused timeline's events
([Q371][qt]). Without a permit nothing is decrypted again; a sight is
given the reason the event cache stored or, for a row it does not hold,
whether `Room::get_encryption_info` finds the row's session.
`read_quoted` is the third caller: a replied-to message that the account
fetched itself is in no event cache, so matrix-sdk does not decrypt it
again when its key comes ([D690][dr]). It concerns one account alone and
takes no permit.

`read_indexed` reads an old message that the account fetched for its own
index, or one that waited in the index for its key ([D893][dr]). The SDK
logs a warning for each message it tries in vain, so `holds_key`, which
is `Room::get_encryption_info`, is asked first, once for each session
([D1432][dr]).

## Gotchas specific to kyubi

1. **Two signatures for `make_http_client`.** The recipe in
   [Building an account's Client](../accounts-and-crypto.md#building-an-accounts-client)
   calls `kyubi_net::make_http_client(&acct, &acct.network)`, while the
   [crate map](../architecture.md#crate-map) and
   [The one HTTP client constructor](../privacy-and-security.md#the-one-http-client-constructor)
   give `make_http_client(EgressPermit)`. Follow the crate map: the
   client is built from the core's `EgressPermit` ([D16][dr]), and the
   accounts recipe needs fixing.
2. **Builder inputs are not live settings.** matrix-sdk 0.20 has no
   setter for the recipient strategy, the decryption settings or
   threading support on a built `Client`
   (`Client::decryption_settings()` is only a getter), so a changed
   `security.encryption.send_to`, `security.encryption.receive_from` or
   `messages.threads.subscriptions` reaches the SDK only through a
   rebuilt `Client`. Do not look for a way to apply it live; route the
   change to an actor restart as [Building a Client](#building-a-client)
   describes.
3. **"No device name" means not calling the method.** An empty string is
   a name: Synapse stores `""` and returns it to key queries, and no
   rename returns a device to none. Do not write the OAuth clearing call
   until [Q12][qt] is answered.
4. **A public receipt still needs the permit.**
   `privacy.activity.read_receipts` chooses the receipt type, or that
   none is sent, not the account. Without a `ReceiptPermit` for the
   focused panel's account, nothing is sent.
5. **`MockClientBuilder` proves nothing about kyubi's construction.** It
   skips discovery, `kyubi-net` and `build_client`, even with kyubi's
   settings passed through `on_builder`. Header, User-Agent, proxy and
   discovery tests must go through the real constructor.
6. **The harness allowlist is not a release feature.** It is non-empty
   only in development builds under a data-root override with a harness
   file. A test that passes by relaxing the `.onion`-only rule, rather
   than by naming its URL in the allowlist, has weakened a production
   check.
7. **The actor never sees feature modules.** It must not import a
   `kyubi-feature-*` crate or compute a claim set; the claim set arrives
   with `OpenTimeline`, and a gate change is `kyubi-ui`'s `OpenTimeline`
   with a new one.
8. **No `/v3/sync` fallback.** A server without MSC4186 is `Unsupported`
   for the first release ([D13][dr]); do not add a fallback path while
   [Q7][qt] is open.
9. **The `socks` feature of matrix-sdk is not needed** and does nothing
   for kyubi: SOCKS support comes from `reqwest/socks` in `kyubi-net`.
10. **Local names may say `kyubi`, wire names may not.** Directory,
    keyring and log names are local ([D23][dr]); headers, device names,
    OAuth metadata, event types, account-data types, state keys and
    unstable identifiers leave the machine.
11. **`SyncService::stop` can lose its stop.** In matrix-sdk-ui 0.20.0,
    `SyncService::start` spawns a supervisor task that spawns the room
    list's and the encryption's sync loops and then reads the stop, and
    each loop subscribes to its sliding sync's stop channel only when it
    is first polled (`RoomListService::sync`,
    `EncryptionSyncService::sync`). A stop sent before that has no
    receiver, and `stop` then waits forever on a loop that keeps
    syncing. An actor stopped soon after it starts hits it: seen
    2026-12-12 as the restore tests hanging under load, on Linux in CI
    and on Windows under `cargo nextest --stress-count`, and 2026-12-22
    in the encryption's loop, stopped 4 ms after a start (B335). Every
    start and stop goes through `actor::sync::AccountSync`: its stop
    waits until 500 ms after the last start, then asks the room list's
    loop again every 100 ms (`RoomListService::stop_sync`, the only
    public one) until `stop` returns. Call `SyncService::stop` nowhere
    else.
12. **A late `/keys/query` answer wipes a new identity's private keys.**
    matrix-sdk 0.21.0 stores the identity of a cross-signing reset once
    the server took it, and takes every key-query answer it handles
    after that for a newer one. One the server gave before still holds
    the old identity, and `IdentityManager::check_private_identity`
    clears the new private keys for it (read and seen 2026-12-22, B333).
    Sync rests while a reset offers new keys
    (`account::identity_reset::rest`). A task that a sync response
    leaves behind goes on after a stop
    (`SlidingSync::send_sync_request`), so the pause also makes one
    query of its own.
13. **A client that starts may make a key backup of its own.** With
    `auto_enable_backups`, `Recovery::setup` makes one where the server
    has none, and does not see one that `Recovery::enable` is making at
    the same moment. The later one replaces the first, whose key is the
    one in secret storage (B334). What touches recovery, the backup or
    the identity first waits for the end of the client's start
    (`account::crypto::Settled`).

## Review checklist

On top of the skill's checklist:

- [ ] No `matrix_sdk::Client::builder` outside `build_client` (and the
      dev-only peer constructor); no `reqwest::Client` outside
      `kyubi-net`.
- [ ] Every decision in the
      [core table](#decisions-that-live-in-kyubi-core) is a `kyubi-core`
      call; no decision sits inside an `async fn`.
- [ ] Every send, receipt, typing notice, pooled decryption and request
      carries its permit by value.
- [ ] Setting keys are read through the resolver for the right context,
      with the names in
      [configuration.md](../configuration.md#initial-registry-outline).
- [ ] No MXID, room ID or server name in a span, log, file or keyring
      name; no `kyubi` in anything sent.
- [ ] A new request path has its egress inventory row; a new third-party
      path passed the review.
- [ ] Tests go through `make_http_client` and `build_client`, or say why
      they use `MockClientBuilder`.
- [ ] Each convention changed here carries its status, and a changed
      design fact was changed in its design document first.

## Open questions

Each question that bears on Matrix code, and where above it applies:

| Q | Topic | Section |
|---|---|---|
| [Q7][qt] | servers without MSC4186; `/v3/sync` fallback | [Building a Client](#building-a-client) |
| [Q10][qt], [Q34][qt], [Q122][qt] | pooled results under strict trust; re-decryption across the pool; the one-time backup download ([Q9][qt] no longer arises, D46) | [Encryption and key sharing](#encryption-and-key-sharing) |
| [Q12][qt] | clearing an OAuth-derived device name | [Onboarding](#onboarding-login-and-sessions) |
| [Q14][qt] | onion homeservers end to end (partly answered 2026-12-02: `.well-known` discovery open) | [Transport and Tor](#transport-and-tor) |
| [Q15][qw], [Q61][qw] | in-memory key export; deleting imported sessions (no longer needed under D46) | [Encryption and key sharing](#encryption-and-key-sharing) |
| [Q123][qw] | MSC4268 bundles dropped under `CrossSignedOrLegacy` when the invitee lacks the inviter's identity | [Encryption and key sharing](#encryption-and-key-sharing) |
| [Q18][qu] | namespace for kyubi's own identifiers (answered: none until a domain, D39) | [Custom events](#custom-events-and-feature-modules), [Onboarding](#onboarding-login-and-sessions) |
| [Q33][qt] | memory per account, low-memory store config | [Building a Client](#building-a-client) |
| [Q37][qt] | sessions and the keyring size limit | [Paths and identifiers](#paths-and-identifiers) |
| [Q41][qt] | timeouts with a custom client | [Transport and Tor](#transport-and-tor) |
| [Q47][qt], [Q48][qt] | reopening a timeline; raw JSON of encrypted items | [Timelines](#timelines-threads-and-spaces) |
| [Q49][qt], [Q63][qw], [Q65][qw] | reactions on `Other` items; stable polls; MatrixRTC types | [Custom events](#custom-events-and-feature-modules) |
| [Q64][qw] | device authorization grant | [Onboarding](#onboarding-login-and-sessions) |
| [Q70][qu] | UI after a failed history share (answered 2026-12-02: retry or invite without history) | [Encryption and key sharing](#encryption-and-key-sharing) |
| [Q121][qu] | the key request a pooled decryption can still queue | [Encryption and key sharing](#encryption-and-key-sharing) |
| [Q71][qt], [Q72][qt] | offline restore; offline mode versus staggered restarts | [Onboarding](#onboarding-login-and-sessions), [Sync](#sync-room-list-and-send-queue) |
| [Q73][qt] | authenticated-only media fetcher | [Building a Client](#building-a-client) |
| [Q74][qt], [Q99][qt] | loopback homeservers in tests; encryption mocks and `build_client` | [Tests](#tests) |
| [Q76][qt] | certificate roots for proxied policies | [Transport and Tor](#transport-and-tor) |
| [Q105][qu] | post-quantum key exchange (first by default since 2026-12-23, D720) | [Versions and features](#versions-and-features) |

[dr]: ../architecture.md#decision-records
[qu]: ../open-questions.md#for-the-user
[qt]: ../open-questions.md#settled-by-a-test-or-prototype
[qw]: ../open-questions.md#waiting-on-upstream
