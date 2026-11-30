# Research: privacy and security MSCs (2026-11-30)

> Research record made on 2026-11-30. It is kept as evidence and is not
> maintained: where it and the design docs disagree, the design docs
> decide.

## Scope and constraints

Goal: identify Matrix Specification Change proposals (MSCs) beyond
kyubi's existing roadmap that kyubi should consider for privacy and
security.

- **Hard constraint:** each candidate must either work without special
  server-side support (client-only over standard Matrix events, state
  events, account data or existing endpoints) or already be implemented
  in actual homeservers (Synapse, Continuwuity or Tuwunel).
- **Non-constraint:** adoption in other Matrix clients is not required.
  Leading the way on a proposal that breaks compatibility with legacy
  clients is acceptable when the privacy or security gain justifies it.
- **Labels:** **[V]** means a primary source was read on 2026-11-30 (an
  MSC markdown file or PR page in `matrix-org/matrix-spec-proposals`,
  the pinned `matrix-sdk 0.20.0` or `ruma 0.18.0` manifests, or a kyubi
  design record). Kyubi reserves "verified" for Verus proofs, so [V]
  means "checked". **[S]** means search summary only, not read in the
  underlying source file. **[I]** means inferred.

## Already covered in kyubi's design

Before evaluating additions, the following privacy and security MSCs are
already planned in [features-and-mscs.md](../features-and-mscs.md),
[privacy-and-security.md](../privacy-and-security.md) or
[accounts-and-crypto.md](../accounts-and-crypto.md) [V]:

- **MSC2285** (private read receipts, spec v1.4) — default in core.
- **MSC3916** (authenticated media, spec v1.11) — core.
- **MSC3861 / 4341 / 4108 / 4388** (OAuth 2.0, device authorization
  grant, QR login and rendezvous) — core / later.
- **MSC4153** (excluding insecure devices, spec v1.18) — core defaults.
- **MSC4268** (encrypted history sharing on invite, spec v1.19) — core
  (D12).
- **MSC4380** (invite blocking toggle, spec v1.18) — core.
- **MSC4278** (media preview config, merged) — core.
- **MSC4284** (policy servers, spec v1.18) — later (`moderation`).
- **MSC4289 / 4291 / 4297** (Room v12, domainless room IDs) — core.
- **MSC4133 / 4175** (extended profile fields / `m.tz`) — `m.tz` off by
  default (Q68).
- **MSC4147** (device keys in Olm-encrypted events, spec v1.15) —
  already implemented in `matrix-sdk 0.20.0` [S].
- **MSC3814** (dehydrated devices) — listed as `later` ("WIP, not
  checked"); re-evaluated below because real server support now exists.

## Summary matrix

| MSC | Topic | Server constraint | PR / spec status (2026-11-30) | SDK / Ruma (0.20.0 / 0.18.0) | Priority |
|---|---|---|---|---|---|
| **MSC4362** (supersedes 3414) | Simplified encrypted state events | Client-only on existing servers [S]; check MSC4186 `required_state` [I] | Open draft (`#4362`, updated 2026-09-05) [V] | `matrix-sdk` `experimental-encrypted-state-events`; `ruma-events` `unstable-msc4362` [V] | High |
| **MSC4483** (+ 4441, 4431) | Encrypted account data (+ profile notes, room name overrides) | Client-only via SSSS [S] | Open (`#4483`, updated 2026-11-19) [V] | None yet [V] | High |
| **MSC4095** | Bundled URL previews | Client-only [V] | Merged 2026-09-28 (`spec-pr-missing`) [V] | `ruma-events` `unstable-msc4095` [V] | High |
| **MSC2313 + 4204 + 4205** | Client-side policy lists with SHA-256 hashed entities | Client-only (standard rooms and state events) [V] | `#4205` open (updated 2026-06-29, `needs-implementation` removed) [V] | Plain state events; no SDK wrapper [I] | High |
| **MSC3912** | Redaction of related events (`with_rel_types`) | Server-side (Synapse `#14260`, `#15705`) [V] + client-side `m.replace` fallback [I] | Open (`#3912`, updated 2023-06-26) [V] | Custom redaction body parameter [I] | High |
| **MSC4494** | Membership-based invite blocking | Server-side (Continuwuity `#485`/`#781` [V]; Synapse `#20056` open [V]) | Open (`#4494`, updated 2026-09-23) [V] | `ruma-events` `unstable-msc4494` [V] | High |
| **MSC4155** | Granular invite filtering | Server-side (Synapse `#18288` [V]; Continuwuity and Tuwunel [S]) | Open (`#4155`, FCP cancelled, `unresolved-concerns`) [V] | Custom account data or ruma PR `#4766` [V] | Medium-High |
| **MSC4293** | Redact on kick/ban (`redact_events`) | Server-side (Synapse `#18540` [V]) + local client enforcement [I] | Open (`#4293`, FCP cancelled, `unresolved-concerns`) [V] | `ruma-events` & `ruma-client-api` `unstable-msc4293` [V] | Medium |
| **MSC1763** (+ 2228) | Room retention (+ self-destructing events) | Server-side (Synapse retention & exp. 2228 [S]), advisory across federation [I] | `#1763` open (updated 2026-09-22) [V] | `ruma-events` & `ruma-client-api` `unstable-msc1763` [V] | Medium |
| **MSC4287** | Sync key-backup preference (`m.key_backup`) | Client-only (account data) [V] | Merged 2026-03-24, in spec v1.19 [V] | `matrix-rust-sdk` `#2842` [V] | Medium |
| **MSC4385** | Pushing secrets to other devices | Client-only (to-device `m.secret.send`) [V] | Open (`#4385`, updated 2026-10-13, `needs-implementation` removed) [V] | `matrix-sdk` `experimental-push-secrets`; `ruma-events` `unstable-msc4385` [V] | Medium |
| **MSC3834 / 4405 / 4588** | Synced TOFU pinning / deprecate emoji SAS / 256-bit SSSS | Client-only [V] | Open (`#3834`, `#4405`, `#4588`) [V] | Partial TOFU in `matrix-sdk-crypto` [V]; others client-side | Medium |
| **MSC3814** *(already `later`)* | Dehydrated devices v2 | Server-side (Synapse `#15929`/`#16010`/`#19896` [V], Tuwunel [S]) | Open draft (`#3814`, updated 2026-07-01) [V] | `matrix-sdk 0.20` `dehydrated_devices()`; `ruma-client-api` `unstable-msc3814` [V] | Re-evaluate |
| **MSC4019** | Encrypted event relationships (`m.relates_to`) | No server change to store, but breaks server `/relations` [I] | Open (`#4019`, updated 2024-07-05) [V] | None; requires client-side aggregation [I] | Experimental |

## Part 1: Client-only MSCs (no server support required)

### 1.1 MSC4362: Simplified Encrypted State Events (supersedes MSC3414)

**Problem.** In encrypted Matrix rooms today, room metadata state events
— `m.room.name`, `m.room.topic`, `m.room.avatar`, `m.room.image_pack`,
widget state and custom state — are stored in plain text on every
participating homeserver [V, MSC3414].

**What MSC3414 proposed (checked in source).**
[`proposals/3414-encrypted-state.md`](https://github.com/matrix-org/matrix-spec-proposals/blob/travis/msc/encrypted-state/proposals/3414-encrypted-state.md)
(branch `travis/msc/encrypted-state`) [V]:

- Leaves 8 protocol-critical state types unencrypted: `m.room.create`,
  `m.room.member`, `m.room.join_rules`, `m.room.power_levels`,
  `m.room.third_party_invite`, `m.room.history_visibility`,
  `m.room.guest_access`, and `m.room.encryption` (`m.space.child` and
  `m.space.parent` are not recommended for encryption because servers
  read them for `/hierarchy`).
- Encrypts other state events with `type: "m.room.encrypted"` and an
  arbitrary (generated, then reused on update) `state_key`, deliberately
  avoiding deterministic hashes of `event_type` so attackers cannot
  target a specific state event. Conflicts between two decrypted events
  claiming the same inner `(type, state_key)` resolve by latest
  `origin_server_ts`, then lexicographic `event_id`.
- For invites, MSC3414 expected servers to include all
  `m.room.encrypted` state events in invite/knock state, and clients to
  request state keys from higher-power-level room members on join.

**Why MSC4362 is the active path.**
[PR #4362](https://github.com/matrix-org/matrix-spec-proposals/pull/4362)
(*Simplified Encrypted State Events*, authored by `kaylendog`, created
2025-09-25, updated 2026-09-05, open draft) [V] supersedes MSC3414 as
the implementation target across the Matrix ecosystem. It keeps the same
8 server-critical state types unencrypted and encrypts remaining room
state under `m.room.encrypted` with Megolm [S].

- **Already in kyubi's pinned crates [V]:**
  - `matrix-sdk 0.20.0`'s `Cargo.toml` defines feature
    `experimental-encrypted-state-events` (enabling it across
    `matrix-sdk-base` and `matrix-sdk-sqlite`, tracking
    `matrix-rust-sdk#5397`).
  - `ruma-events 0.36.0`'s `Cargo.toml` defines `unstable-msc4362`.
  - Element Web (`element-web#30877`, `#31513`) and `matrix-js-sdk`
    (`#4994`) also carry experimental implementations [V, PR #4362].
- **Server constraint:** existing homeservers store and relay
  `m.room.encrypted` state events without server-side changes [S].
  *Unchecked detail:* verify before implementation whether MSC4186
  Simplified Sliding Sync `required_state` fetches encrypted state
  (`["m.room.encrypted", "*"]`) cleanly against Synapse, Continuwuity
  and Tuwunel [I].
- **Compatibility and D23 tradeoff:** clients without MSC4362 cannot
  display the room's name, topic or avatar, and new joiners without
  history keys (MSC4268) cannot decrypt prior encrypted state. Receiving
  and decrypting MSC4362 state has no wire fingerprint; *enabling*
  encrypted state on a room is visible in `m.room.encryption` and room
  state, so under D23 it should be opt-in per room with a compatibility
  and fingerprinting notice [I].

### 1.2 MSC4483: Encrypted Account Data (with MSC4441 and MSC4431)

**Source:**
[PR #4483](https://github.com/matrix-org/matrix-spec-proposals/pull/4483)
(authored by `thetayloredman`, created 2026-05-25, updated 2026-11-19,
open, `needs-implementation`, `matrix-js-sdk#5424`) [V].

- **Mechanism:** encrypts designated client-only `account_data` entries
  using an Account Data Key (ADK) managed through SSSS
  (`m.secret_storage.v1.aes-hmac-sha2`), while excluding server-read
  account data such as `m.push_rules` [S].
- **Server constraint:** none. Homeservers already store account data as
  opaque JSON.
- **Related proposals referencing #4483 [V]:**
  - **MSC4441** (*User Profile Annotations / "Profile Notes"*): private
    notes attached to other users' profiles; explicitly relies on
    MSC4483 so the homeserver cannot read personal notes [S].
  - **MSC4431** (*Personalised room name overrides*): private per-user
    room aliases/names.
- **Kyubi synergy:** kyubi's `configuration.md` and `Q18` already plan
  optional encrypted settings sync in account data. Adopting MSC4483's
  SSSS envelope gives kyubi a standards-track encryption container
  instead of a custom format, though the unstable ADK identifier is
  visible to the homeserver and stays opt-in under D23 [I].

### 1.3 MSC4095: Bundled URL Previews

**Source:**
[PR #4095](https://github.com/matrix-org/matrix-spec-proposals/pull/4095)
(authored by `tulir`, **merged 2026-09-28**, label `spec-pr-missing`)
and
[`4095-bundled-url-previews.md`](https://raw.githubusercontent.com/matrix-org/matrix-spec-proposals/840a96c54b861f01314ba5626097322409953acf/proposals/4095-bundled-url-previews.md)
[V].

- **Mechanism [V]:** adds `m.url_previews` (an array of OpenGraph
  objects) directly inside message content (including inside Megolm
  ciphertext):
  - `matrix:matched_url` names the URL from `body` (or `m.text` in
    extensible events); receiving clients SHOULD verify it appears in
    `body` and ignore entries without a match.
  - In encrypted rooms, preview thumbnails SHOULD be encrypted as an
    `EncryptedFile` under `matrix:image:encrypted` (omitting
    `og:image`).
  - An empty `m.url_previews: []` instructs receivers not to preview any
    URL in the message (subsuming MSC2385).
  - Clients MAY ignore bundled preview data in unencrypted public rooms
    to defend against spoofed preview cards, while still honoring
    `m.url_previews` as the allowlist of previewable URLs.
- **Server constraint:** 100% client-only [V].
- **Ecosystem and crate support [V]:** shipped in Beeper, gomuks
  (`#560`/`#563`), Voyage and mautrix bridges; `ruma-events 0.36.0`
  already includes `unstable-msc4095`.
- **Kyubi synergy:**
  [privacy-and-security.md](../privacy-and-security.md) already names
  MSC4095 for `privacy.url_previews.render_bundled` and future
  `privacy.url_previews.client_fetch`, but it is not yet tracked in
  [features-and-mscs.md](../features-and-mscs.md). Rendering bundled
  previews has zero third-party egress (`mxc://` thumbnails obey
  `privacy.media.autoload`); sender-side generation stays off by default
  and uses a per-destination isolated Tor slot under D16 [I].

### 1.4 MSC2313 + MSC4204 + MSC4205: Client-Side Policy Lists with Hashed Entities

**Source:**
[PR #4205](https://github.com/matrix-org/matrix-spec-proposals/pull/4205)
(*Hashed moderation policy entities*, authored by `Gnuxie`, updated
2026-06-29, open, `needs-implementation` removed; implemented in
Draupnir `#761`, Meowlnir `#4`, `matrix-protection-suite #88`) [V].

- **Mechanism:** MSC2313 publishes moderation rules
  (`m.policy.rule.{user,room,server}`) as state events in ordinary
  Matrix rooms; MSC4204 adds `m.takedown`; **MSC4205** allows rules to
  omit cleartext entity strings and publish padded base64 SHA-256
  digests under `content.hashes.sha256` instead [S]. A consumer hashes
  users, rooms or servers it actually encounters locally and checks
  membership against the list, preventing public ban lists from acting
  as plaintext harassment directories [S].
- **Server constraint:** zero server support required; policy lists are
  ordinary Matrix rooms [V].
- **Why kyubi can lead:** moderation bots already publish and consume
  MSC4205 lists, while end-user clients almost never consume them. A
  kyubi module letting users subscribe to policy rooms locally can hide
  or warn on flagged users, spam servers, unsolicited invites and
  malicious rooms **without** contacting a third-party MSC4284 policy
  server (avoiding the D16 egress of inventory row 14). Matching and
  rule evaluation over plain strings/hashes belongs in `kyubi-core`
  (D15) [I].
- **Privacy caveat:** joining a policy room is visible to the user's
  homeserver and the room's participating servers like any room join,
  and MSC4205 hashes do not resist offline dictionary attacks against
  enumerated Matrix user/server lists [S, I].

### 1.5 Client-side E2EE hygiene MSCs (MSC4287, MSC4385, MSC3834, MSC4405, MSC4588)

- **MSC4287 (*Sharing key backup preference between clients*):**
  [PR #4287](https://github.com/matrix-org/matrix-spec-proposals/pull/4287)
  (**merged 2026-03-24**, in **spec v1.19**; implemented in
  `matrix-rust-sdk#2842` and Element Web `#29290`) [V]. Uses
  `m.key_backup` account data so when a privacy-conscious user
  deliberately disables server-side key backup, other clients respect
  that choice instead of prompting to re-enable backup. Missing from
  kyubi's roadmap.
- **MSC4385 (*Pushing secrets to other devices*):**
  [PR #4385](https://github.com/matrix-org/matrix-spec-proposals/pull/4385)
  (authored by `uhoreg`, updated 2026-10-13, open,
  `needs-implementation` removed; waiting on SCT review) [V]. Allows
  verified devices to push updated secrets (backup key, dehydration key)
  via `m.secret.send` without a prior `m.secret.request`. Already wired
  into kyubi's pinned crates: `matrix-sdk 0.20.0` has
  `experimental-push-secrets` and `ruma-events 0.36.0` has
  `unstable-msc4385` [V].
- **MSC3834 (*Opportunistic user key pinning / TOFU*):**
  [PR #3834](https://github.com/matrix-org/matrix-spec-proposals/pull/3834)
  (open, updated 2026-03-25, `needs-implementation`) [V]. `richvdh`
  notes on 2026-03-25 that `matrix-sdk-crypto` already does local TOFU
  pinning of master signing keys, whereas MSC3834 adds cross-device sync
  of TOFU trust [V]. Kyubi should at minimum surface local identity
  changes loudly without silent re-pinning, and track synced TOFU.
- **MSC4405 (*Deprecate the emoji method for SAS verification*):**
  [PR #4405](https://github.com/matrix-org/matrix-spec-proposals/pull/4405)
  (authored by `uhoreg`, created 2026-01-20, open,
  `needs-implementation`; competing proposals `#4404` and `#4347` exist)
  [V]. Client-only UX choice: defaulting kyubi's SAS UI to decimal
  numbers avoids cross-OS emoji font ambiguity while still accepting
  emoji if a peer only offers it [I].
- **MSC4588 (*Exactly 256 bits for
  `m.secret_storage.v1.aes-hmac-sha2`*):**
  [PR #4588](https://github.com/matrix-org/matrix-spec-proposals/pull/4588)
  (authored by `andybalaam`, created 2026-11-26, updated 2026-11-30,
  open) [V]. Cryptographic tightening for SSSS key length; cheap to
  enforce if kyubi writes any direct SSSS code (e.g. for MSC4483).
- *(Also noted in `matrix-sdk 0.20.0` `Cargo.toml` [V]:
  `experimental-x509-identity-verification` for X.509 certificate
  identity verification — enterprise-focused, lower priority for kyubi
  unless requested.)*

### 1.6 MSC4019: Encrypted Event Relationships (experimental / watch)

**Source:**
[PR #4019](https://github.com/matrix-org/matrix-spec-proposals/pull/4019)
(authored by `tusooa`, created 2023-05-20, updated 2024-07-05, open,
`needs-implementation`; author notes `libkazv` sends outbound relations
encrypted in encrypted rooms) [V].

- **Problem:** Matrix currently leaves `m.relates_to` outside the Megolm
  ciphertext so servers can run `/relations` and thread summaries,
  leaking reply, thread, edit and reaction graphs to every participating
  homeserver [S].
- **Server constraint and cost:** servers store encrypted events without
  changes, but stop indexing relations. That breaks `/relations`,
  `ThreadListService`, MSC4306 thread subscriptions and relation display
  in non-supporting clients [I]. Because kyubi already designs
  client-side aggregation
  ([features-and-mscs.md](../features-and-mscs.md#limits-of-the-module-path)),
  this is feasible only as an explicit, opt-in high-privacy room
  experiment after reading PR #4019's markdown directly.

## Part 2: Server-side MSCs implemented in actual homeservers

### 2.1 MSC4494: Membership-Based Invite Blocking

**Source:**
[PR #4494](https://github.com/matrix-org/matrix-spec-proposals/pull/4494)
(authored by `timedoutuk`, created 2026-06-24, updated 2026-09-23, open,
`A-Safety`) [V].

- **What it fixes:** MSC4380 (spec v1.18, already in kyubi core) offers
  only a blanket "block all invites" toggle. MSC4494 adds a middle
  ground: automatically reject invites from users who do not share at
  least one **non-public** room with the recipient [S].
- **Real server and crate support:**
  - Implemented in **Continuwuity** (referenced by `#485` and `#781` on
    PR #4494; experimental `msc4494`) [V, S].
  - `ruma-events 0.36.0` already has `unstable-msc4494` (from Ruma
    `#2553`) [V].
  - Synapse implementation PR open (`#20056`) [V].

### 2.2 MSC4155: Granular Invite Filtering

**Source:**
[PR #4155](https://github.com/matrix-org/matrix-spec-proposals/pull/4155)
(authored by `Johennes`, updated 2026-06-30, open, FCP cancelled with
`unresolved-concerns`; Synapse `#18288`, Ruma `#4766`) [V].

- **What it fixes:** per-sender and per-server allow, ignore and block
  rules for incoming invites [S].
- **Real server support:** implemented behind experimental flags in
  **Synapse** (`msc4155_enabled`), **Continuwuity** and **Tuwunel** [S].
- **Kyubi fit:** gate behind `/versions` alongside MSC4380 and MSC4494
  so kyubi exposes whichever invite-control tier the account's server
  advertises. Note the cancelled FCP means wire details could still
  shift before stabilization [V].

### 2.3 MSC3912: Redaction of Related Events (`with_rel_types`)

**Source:**
[PR #3912](https://github.com/matrix-org/matrix-spec-proposals/pull/3912)
(authored by `babolivier`, updated 2023-06-26, open,
`needs-implementation`; Synapse PRs `#14260` and `#15705`,
`matrix-js-sdk` `#2954`/`#3420`) [V].

- **Privacy bug fixed:** standard Matrix redaction strips only the
  target event; any `m.replace` edit events (plus reactions and thread
  replies) remain unredacted on homeservers. A user who edits a message
  to remove leaked PII and then redacts the message still leaves every
  edit revision intact on servers [S, I].
- **Mechanism:** adds `with_rel_types` (e.g. `["m.replace"]` or `["*"]`)
  to redaction requests so the homeserver cascades redactions server
  side [V, S].
- **Real server support:** implemented in **Synapse** (`#14260`,
  `#15705`, `experimental_features.msc3912_enabled`) [V, S].
- **Hybrid strategy for kyubi:** send `with_rel_types` when the server
  advertises MSC3912, and fall back to client-side redaction of known
  `m.replace` edit events on servers that do not [I].

### 2.4 MSC4293: Redact on Kick/Ban

**Source:**
[PR #4293](https://github.com/matrix-org/matrix-spec-proposals/pull/4293)
(authored by `turt2live`, created 2025-05-27, updated 2026-03-12, open,
FCP cancelled with `unresolved-concerns`; Synapse PR `#18540`, Mjolnir
`#612`, `matrix-js-sdk`/`element` PRs `#4867`, `#626`) [V].

- **Mechanism:** sets `redact_events: true` (unstable:
  `org.matrix.msc4293.redact_events`) on a kick/ban `m.room.member`
  event. Supporting servers and clients treat that user's prior and
  late-arriving events as redacted without flooding the DAG with
  individual redaction events [S].
- **Real server and crate support:** implemented in **Synapse**
  (`#18540`, `msc4293_enabled`) [V, S]; `ruma-events 0.36.0` and
  `ruma-client-api 0.26.0` both already ship `unstable-msc4293` [V].
  Kyubi can also honor `redact_events: true` locally on receive even
  when a server does not enforce it [I].

### 2.5 MSC1763 (Room Retention Policies) and MSC2228 (Self-Destructing Events)

**Source:**
[PR #1763](https://github.com/matrix-org/matrix-spec-proposals/pull/1763)
(authored by `ara4n`, open, updated 2026-09-22) [V]; MSC2228 [S].

- **Mechanism:** `m.room.retention` (MSC1763) sets `max_lifetime` /
  `min_lifetime` in milliseconds so servers purge old messages and omit
  them from sync; MSC2228 adds per-message expiration [S].
- **Real server and crate support:** **Synapse** has implemented MSC1763
  (`retention.enabled`) and experimental MSC2228 since Synapse 1.7 [S];
  `ruma-events 0.36.0` and `ruma-client-api 0.26.0` both ship
  `unstable-msc1763` [V].
- **Threat-model caveat:** enforcement across federation is voluntary;
  remote servers and modified clients may retain expired events. Kyubi
  must label retention as advisory across federation while still
  displaying the policy, allowing admins to configure it, and purging
  expired items locally [I].
- **Adjacent option with MSC4140 (already `later`):** on servers
  supporting MSC4140 delayed events, a sending client could schedule a
  delayed `m.room.redaction` for short-lived messages (bounded by server
  delay limits) so redaction executes even if the sender goes offline
  [I].

### 2.6 MSC3814: Dehydrated Devices v2 (re-evaluation of existing roadmap row)

**Source:**
[PR #3814](https://github.com/matrix-org/matrix-spec-proposals/pull/3814)
(authored by `uhoreg`, open draft, updated 2026-07-01; Synapse PRs
`#15929`, `#16010`, `#19896`; `matrix-rust-sdk` `#5392`, `#5397`) [V].

- [features-and-mscs.md](../features-and-mscs.md#roadmap) currently
  marks MSC3814 as `later` with "WIP, not checked".
- It now has real server implementations in **Synapse**
  (`msc3814_enabled`, including the `#19896` GET `/events` update) [V,
  S] and **Tuwunel** [S], plus `ruma-client-api 0.26.0`
  `unstable-msc3814` and `matrix-sdk 0.20.0`'s
  `Encryption::dehydrated_devices()` [V].
- Worth re-evaluating upward for Tor or single-device desktop users who
  are offline for stretches; D23 is already handled by passing `None` so
  the SDK uses its standard `"Dehydrated device"` name [V,
  accounts-and-crypto.md].

### 2.7 Lower-priority operational privacy: MSC3881 and MSC3890

- **MSC3881** (*Remotely toggle push notifications for another client*):
  implemented in **Synapse** (`msc3881_enabled`) [S]. Useful if a user
  wants to silence a phone's push notifications from desktop kyubi.
- **MSC3890** (*Remotely silence local notifications*): client-only
  account data [S].

## Part 3: Excluded by the server-implementation constraint

Checked and ruled out for now because they require server support not
yet shipped in production homeservers:

- **MSC3480 (*Make device names private*):**
  [PR #3480](https://github.com/matrix-org/matrix-spec-proposals/pull/3480)
  (open, updated 2025-07-09, `needs-implementation`; duplicate
  [PR #3945](https://github.com/matrix-org/matrix-spec-proposals/pull/3945)
  closed as `obsolete`) [V]. Synapse only had an unmerged prototype
  branch (`anoa/msc3480`) [S] and instead defaults
  `allow_device_name_lookup_over_federation: false` as a server config.
  Kyubi's D23 (omitting device display names by default) covers most of
  the risk client-side.
- **MSC3911 (*Linking media to events*):**
  [PR #3911](https://github.com/matrix-org/matrix-spec-proposals/pull/3911)
  (open, updated 2026-04-16, `needs-implementation`) [V]. On 2026-03-24
  both `richvdh` and `turt2live` confirmed it is stalled (stickers
  incompatibility; Foundation T&S blocked on other work; WIP alternative
  MSC4396 has other issues) [V].
- **MSC4244 / MSC4256 / MSC4245 (*RFC 9420 MLS for Matrix and Immutable
  Encryption Algorithm*):**
  [PR #4244](https://github.com/matrix-org/matrix-spec-proposals/pull/4244)
  (open draft, updated 2025-02-03) and
  [PR #4245](https://github.com/matrix-org/matrix-spec-proposals/pull/4245)
  (open, updated 2025-02-18, `needs-implementation`) [V]. Important
  long-term forward-secrecy and anti-downgrade upgrades, but no
  production server room version exists yet.
- **MSC4014 (*Pseudonymous Identities*):** architectural draft requiring
  deep server and federation changes [S].
- **Post-quantum E2EE (Matrix issue #975):** no finalized Matrix E2EE
  MSC yet [S]. Transport-layer PQ TLS is already decided out by D23 and
  Q105 [V].

## Part 4: Design interactions specific to kyubi

1. **D23 ("Nothing on the wire names kyubi") vs. leading the way [I]:**
   - *Receive-only paths* (decrypting MSC4362 state, rendering MSC4095
     previews, locally honoring MSC4293 `redact_events: true`, reading
     MSC4287 `m.key_backup`) emit nothing distinctive on the wire and
     can safely be enabled by default.
   - *Write/send paths* for experimental MSCs (enabling MSC4362 on a
     room, writing MSC4483 encrypted account data with an unstable ADK
     type, sending MSC4095 client-fetched previews, sending MSC4019
     encrypted relations) distinguish the client to homeservers and can
     break non-supporting clients. They should default to **off**
     (`Experimental` maturity) and warn about both client compatibility
     and D23 fingerprintability when enabled.
2. **D16 (Third-party egress) [I]:**
   - Rendering MSC4095 previews and consuming MSC2313/4205 policy rooms
     contact only the account's own homeserver (zero third-party
     egress).
   - Generating MSC4095 previews (`privacy.url_previews.client_fetch`)
     contacts arbitrary linked hosts and requires the full D16
     third-party egress review (sender-triggered only, per-destination
     isolated Tor slot).
3. **D15 (`kyubi-core` Verus decisions) [I]:**
   - MSC2313/4204/4205 policy rule evaluation and SHA-256 digest
     matching, MSC1763/2228 expiry decisions, MSC4095
     `matrix:matched_url` / trust decisions, and MSC4380/4494/4155
     invite-tier resolution are pure plain-data decisions suitable for
     `kyubi-core`.

## Part 5: Checks needed before writing code

Items left unverified in source on 2026-11-30:

1. Read the full proposal markdown of MSC4362, MSC4483, MSC4494,
   MSC4155, MSC3912, MSC4293, MSC4205 and MSC4019 to pin exact unstable
   event/account-data keys and `/versions` feature flag strings.
2. Test `matrix-sdk 0.20.0`'s `experimental-encrypted-state-events`
   (MSC4362) against MSC4186 Simplified Sliding Sync on Synapse,
   Continuwuity and Tuwunel.
3. Confirm current Continuwuity and Tuwunel support (default vs. opt-in
   config) for MSC4494, MSC4155, MSC3814, MSC4293, MSC3912 and MSC1763
   directly in their release tags or source trees.
