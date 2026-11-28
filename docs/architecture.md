# Architecture

Kyubi is a desktop Matrix client in Rust. Its interface is built with
GPUI and laid out in tiling panels that the keyboard drives completely.
Several Matrix accounts are online at once in one window. It has a
privacy posture strict enough to route any account through Tor, a
feature-module system for MSCs, and a scoped configuration system
modelled on VS Code's. Its small, pure decision-making core is formally
verified with Verus.

This document is the spine the other design documents hang from. Its
crate names, glossary and decision records are the ones every other
document uses. A change to any of them starts here.

Status: **design only**. No code exists yet. Every crate, file and
command named below is planned unless it says otherwise. Versions were
checked on 2026-11-28 and are recorded in
[dependencies.md](dependencies.md).

## Contents

- [Requirements](#requirements)
- [Shape of the system](#shape-of-the-system)
- [Crate map](#crate-map)
- [Runtimes and threads](#runtimes-and-threads)
- [Data flow](#data-flow)
- [On-disk layout](#on-disk-layout)
- [Glossary](#glossary)
- [Decision records](#decision-records)

## Requirements

These are the project's founding requirements, as given. Each row names
the document that designs it.

| # | Requirement | Designed in |
|---|---|---|
| R1 | Rust, with parts verified with Verus | this document; [verification.md](verification.md) |
| R2 | GPUI layout of tiling panels, optimized for the keyboard, mouse fully optional | [ui-and-keyboard.md](ui-and-keyboard.md) |
| R3 | Light and dark themes, following the system by default | [ui-and-keyboard.md](ui-and-keyboard.md#themes-and-appearance) |
| R4 | Several accounts live and usable at once (not a switcher), sharing session keys | [accounts-and-crypto.md](accounts-and-crypto.md) |
| R5 | Privacy and security first: no PII in device display names, built-in optional Tor routing, and the rest | [privacy-and-security.md](privacy-and-security.md) |
| R6 | Threads, spaces and modern MSCs, with an architecture that makes new features and MSCs easy to add | [features-and-mscs.md](features-and-mscs.md) |
| R7 | Highly configurable: profiles, scopes (per room or space), defaults, descriptions, editable in the UI and in JSONC, YAML and TOML files, with schema validation | [configuration.md](configuration.md) |

R4's "sharing session keys" is read as making Megolm room keys that one
of the user's own local accounts holds usable by another of them, where
both are members of the room.
[accounts-and-crypto.md](accounts-and-crypto.md) states that reading and
its limits. It is listed as question Q1 in
[open-questions.md](open-questions.md) until the user confirms it.

## Shape of the system

```mermaid
flowchart TB
    subgraph gui["kyubi process"]
        ui["kyubi-ui<br/>GPUI views, workspace, keymap, themes"]
        features["feature modules<br/>threads, spaces, polls, ..."]
        settings["kyubi-settings<br/>files, schema, edits, watch"]
        core["kyubi-core (Verus)<br/>layout, resolver, key-share policy,<br/>identifiers, device names"]
        matrix["kyubi-matrix<br/>one actor per account<br/>matrix-sdk Clients"]
        net["kyubi-net<br/>the one HTTP client constructor"]
        ui --> features
        ui --> settings
        ui --> core
        features --> matrix
        settings --> core
        matrix --> core
        matrix --> net
    end
    subgraph torproc["kyubi-tor process (separate workspace)"]
        socks["SOCKS5 bridge<br/>per-account credentials"]
        arti["arti-client<br/>one TorClient, isolated handles"]
        socks --> arti
    end
    net -- "socks5h://user:pass@127.0.0.1:port" --> socks
    net -- "direct (no_proxy) or user proxy" --> internet(("homeservers"))
    arti --> tor(("Tor network"))
```

Four boundaries shape everything else:

1. **The verified core is pure.** `kyubi-core` holds only synchronous,
   deterministic logic over plain data. It does no I/O, uses no async
   code, and depends on no GPUI, matrix-sdk, tokio or serde. Every other
   crate calls it and treats its answers as decisions. Each one is a
   layout edit, a resolved setting, or a permission to move a key
   ([verification.md](verification.md)). Any logic that *can* live there
   *does* (D15). The shell crates are kept to I/O, library calls,
   rendering and conversion.
2. **Two executors, one bridge.** GPUI runs the main thread and its own
   executors. matrix-sdk and arti need tokio. Kyubi owns one
   multi-thread tokio runtime and crosses the boundary only through
   `gpui_tokio` and channels
   ([Runtimes and threads](#runtimes-and-threads)).
3. **One network constructor.** Only `kyubi-net` may build a
   `reqwest::Client`. Clippy's `disallowed-methods` lint enforces this
   everywhere else. GPUI's own HTTP client is left as `NullHttpClient`,
   so no view can fetch a URL
   ([privacy-and-security.md](privacy-and-security.md)).
4. **Tor runs in its own process.** `kyubi-tor` embeds arti behind a
   local SOCKS5 bridge. It is a separate Cargo workspace because arti
   0.48 and matrix-sdk 0.20 link incompatible `libsqlite3-sys` versions
   (D5).

## Crate map

All crates live under `crates/` in one Cargo workspace, except
`kyubi-tor`, which lives in `tor/`, a second workspace with its own
`Cargo.lock`.

| Crate | Kind | Holds | Depends on |
|---|---|---|---|
| `kyubi` | bin | Startup, argument parsing, wiring, the tokio runtime, the window | everything below |
| `kyubi-ui` | lib | GPUI views: the workspace (tiling), panels, room list, timeline, composer, command palette, which-key overlay, settings editor, themes, the keymap loader | `kyubi-core`, `kyubi-settings`, `kyubi-matrix`, `kyubi-feature-api`, `gpui`, `gpui-component` |
| `kyubi-feature-api` | lib | The `FeatureModule` trait, `Gate`, and the renderer, action, keybinding and settings registries | `kyubi-settings`, `ruma` types, `gpui` |
| `kyubi-feature-*` | lib | One feature or MSC each: `threads`, `spaces`, `polls`, `image-packs`, ... | `kyubi-feature-api`, `kyubi-matrix` |
| `kyubi-matrix` | lib | Account actors, one `matrix_sdk::Client` each; sync, room list, timelines and send queue streamed to the UI; key-share execution; device naming | `kyubi-core`, `kyubi-net`, `matrix-sdk`, `matrix-sdk-ui`, tokio |
| `kyubi-net` | lib | `make_http_client(account, NetworkPolicy)`, the Tor helper supervisor, the bootstrap status stream | `reqwest` with `socks`, tokio |
| `kyubi-settings` | lib | The `Setting` registry, per-scope JSON Schema generation, the JSONC, YAML and TOML adapters (read, validate, lossless edit), file watching, diagnostics, conversion into `kyubi-core`'s layer model | `kyubi-core`, `kyubi-settings-macros`, `schemars`, `jsonschema`, `jsonc-parser`, `toml_edit`, `serde-saphyr`, `yaml-edit`, `notify` |
| `kyubi-settings-macros` | proc-macro | `#[derive(Setting)]`: the all-`Option` content twin, schema keywords, `inventory` registration | `syn`, `quote` |
| `kyubi-core` | lib, Verus `verify = true` | The layout tree, the settings resolver, the key-share policy, Matrix identifier and URI parsers, the device-name generator, the log redactor | `vstd` only |
| `gpui_tokio` | lib, vendored | Zed's Apache-2.0 bridge between GPUI tasks and a tokio runtime, copied with its licence notice | `gpui`, tokio |
| `kyubi-tor` | bin, separate workspace `tor/` | arti `TorClient`, the SOCKS5 bridge, the bootstrap reporter on stdout | `arti-client`, tokio |
| `kyubi-socks` | lib, Verus, in `tor/` | The SOCKS5 subset parser and the credential-to-account map | `vstd` only |

Feature modules depend on `kyubi-feature-api` and `kyubi-matrix`, never
on each other or on `kyubi-ui`'s internals. The rule keeps a module
removable by deleting its crate and its line in `kyubi`'s feature list
([features-and-mscs.md](features-and-mscs.md)).

## Runtimes and threads

- **The main thread** runs GPUI: rendering, input, focus, and every
  view's state. Views never block, and they never `.await` a tokio-only
  future directly.
- **The tokio runtime** is one multi-thread runtime that `kyubi` creates
  at startup and hands to `gpui_tokio::init_from_handle`. It hosts every
  account actor, every matrix-sdk task, the Tor supervisor and file
  watching.
- **Account actors.** Each local account is one actor task that owns its
  `matrix_sdk::Client`, its `SyncService`, its `RoomListService` and its
  open `Timeline`s. The UI sends it commands over an mpsc channel. It
  answers with streams of `eyeball-im` `VectorDiff`s and status values.
  A GPUI-side `cx.spawn` loop drains each stream, applies the diffs, for
  example `ListState::splice` for a timeline, and calls `cx.notify()`.
- **Background work that is neither** (image decoding, search indexing,
  schema validation of a large file) runs on GPUI's background executor.
- **Tests.** GPUI's deterministic test dispatcher does not run tokio
  tasks. The UI therefore talks to accounts only through the
  `AccountHandle` trait, so view tests use a fake. `kyubi-matrix` is
  tested under `#[tokio::test]` against a mock homeserver.

## Data flow

**Startup.** `kyubi` resolves the application scope. It reads the
account registry and starts the Tor helper if any account needs it. Then
it starts each account actor, staggered by a random per-account delay
(D11), and opens the window with the last saved layout.

**A message arrives.** The account's `SyncService` updates the room list
and any open timeline. The actor forwards the `VectorDiff`s. The
timeline panel applies them. Each item is rendered by the renderer
registry's match for its content, or by the generic fallback.
Notification policy comes from the settings resolver, evaluated for
(account, room).

**The user sends.** The composer is bound to the panel's (account,
room). Its header always shows which account sends. The send goes to
that account's actor and through matrix-sdk's send queue, so a local
echo appears at once.

**A setting changes.** An edit made in the UI becomes a `SettingEdit`
for one scope file. The format adapter applies it without disturbing the
rest of the file and writes the file atomically. The watcher sees the
write and the store reparses. `kyubi-core` resolves the new value for
every affected context, and the subscribers that depend on that key are
notified.

## On-disk layout

Directories follow each platform's conventions through the `directories`
crate (`ProjectDirs` for `kyubi`). Nothing under them is named with an
MXID, a room ID or a homeserver name.

```text
<config>/                      plain text; the user edits it
  settings.{jsonc|yaml|toml}   application scope
  keymap.{jsonc|yaml|toml}     user keymap
  profiles/<name>/settings.*   profile scope
  accounts/<acct-id>/settings.*  account scope, including its space and room tables
  schemas/                     generated JSON Schemas, one per scope
  policy.{jsonc|yaml|toml}     optional user lock file (machine policy lives elsewhere)
<data>/
  accounts.json                registry: acct-id to display label, homeserver, network policy
  accounts/<acct-id>/sdk/      matrix-sdk SQLite stores, encrypted with the account key
  accounts/<acct-id>/media/    kyubi's own encrypted caches
  tor/state/                   arti state (guard selection)
<cache>/
  tor/                         arti directory cache
  accounts/<acct-id>/          disposable caches
```

`acct-id` is `acct-` followed by a random UUID. The account key and the
serialized session live in the OS keyring, under that ID and never under
the MXID
([privacy-and-security.md](privacy-and-security.md#at-rest)).

## Glossary

The terms below are used with exactly these meanings in every document
and skill.

| Term | Meaning |
|---|---|
| **local account**, **account** | One logged-in Matrix session on this machine: one user ID on one homeserver, one device, one `matrix_sdk::Client`, identified locally by its `acct-id`. Two accounts may have the same user ID only if the user deliberately logs in twice. |
| **account actor** | The tokio task that owns one account's `Client` and services and talks to the UI over channels. |
| **context** | The pair (account, room) or (account, space) that a panel, a setting lookup or an action applies to. Rooms are always seen *through* an account. |
| **window** | One OS window. It has one active **profile** and one **workspace**. |
| **workspace** | A window's layout tree and the panels in it. |
| **layout tree** | The verified data structure in `kyubi-core::layout`. Its interior nodes are **splits** (an axis, two or more children, integer weights). Its other nodes are **tab groups** (an ordered list of panels, one active). Every panel lives in exactly one tab group. |
| **panel** | A leaf of the workspace: one view instance with its context, for example the timeline of (account A, room R) or a thread of it. |
| **view** | A kind of panel: room list, timeline, thread, thread list, members, space browser, settings, log, account manager, and the rest. |
| **focus** | The one panel that receives keystrokes. It is also the context that receipts and typing notices may be sent from (D11). |
| **action** | A named GPUI action, `namespace::Name`, optionally with JSON arguments. It is what a key binding, a palette entry or a menu item invokes. |
| **key context** | A GPUI key-context identifier on the element tree (`Workspace`, `RoomList`, `Timeline`, `Composer`, ...). Bindings are matched against it. |
| **scope** | One configuration layer: `default`, `application`, `profile`, `account`, `space`, `room`, `session`, `policy`, in increasing precedence ([configuration.md](configuration.md#scopes)). |
| **condition block** | A key such as `"[dm]"` or `"[encrypted]"` inside a scope's file, holding overrides that apply where the condition holds. It is the analogue of VS Code's `"[python]"`. |
| **max scope** | The narrowest scope at which a setting may be set. A value written at a narrower scope is ignored with a diagnostic. |
| **merge kind** | How a setting combines across scopes: `replace`, `deep-merge`, `union`, or `tighten-only` (a narrower scope may only move the value toward the safe end of its order). |
| **feature module** | A crate implementing `FeatureModule`. It contributes event types, timeline renderers, actions, key bindings, settings and composer commands for one feature or MSC. |
| **gate** | The four checks a feature module passes before it is active for a context. They are *build* (compiled in), *flag* (enabled by setting), *server* (spec version or `unstable_features` flag, per account), and *room* (room version or state). |
| **network policy** | Per account: `tor` (embedded helper), `tor-external` (user's SOCKS endpoint), `proxy` (user's proxy, not anonymous), or `direct`. |
| **key share** | Copying Megolm inbound sessions from one local account's crypto store into another's, under the key-share policy ([accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)). |
| **verified** | Proved by Verus against a written specification. Tests passing is "tested", never "verified". |

## Decision records

Each record has an ID, a status and its reason. **Accepted** means the
design depends on it. **Proposed** means it is the recommendation, open
to revision before code depends on it. **Open** questions live in
[open-questions.md](open-questions.md). Superseding a record means
marking it superseded and adding a new one. Records are never silently
rewritten.

### D1. One Rust toolchain, pinned to the Verus release's (accepted)

The workspace pins Rust **1.100.0** in `rust-toolchain.toml`, with the
components rustfmt and clippy. This is the toolchain the pinned Verus
release (`release/0.2026.11.22.1ce6a59`) requires. It meets matrix-sdk
0.20's MSRV of 1.96, and it is the toolchain Zed itself pins. Verus and
the workspace move together: a Verus bump that changes its toolchain
bumps `rust-toolchain.toml`, `vstd` and the Verus binary in one commit.

Reason: one toolchain means `cargo verus build` and `cargo build`
compile the same graph with the same compiler, and nobody has to explain
why two compilers disagree. Rust 1.90, installed on the development
machine on 2026-11-28, cannot build matrix-sdk 0.20.

### D2. GPUI from the gpui-pre snapshot that gpui-component pins, behind a facade (proposed)

Depend on `gpui-component` 0.11 and on
`gpui = { package = "gpui-pre", version = "=0.3.14" }`, exactly the
snapshot it pins. Bump only when gpui-component bumps. Views import GPUI
through `kyubi-ui`. No other crate uses gpui-component directly, so
moving to a git dependency on `zed-industries/zed` later stays a change
to one crate's imports.

Reason: the official `gpui` crate on crates.io (0.2.2, 2025-10-22) is 13
months stale. It lacks AccessKit and `ListState::set_follow_mode`.
gpui-component supplies the input, dock data model, lists and
accessibility work kyubi would otherwise write first. The cost is supply
chain: `gpui-pre` is republished weekly by one person without trusted
publishing. Before a public release, verify the snapshot's commit
against upstream with `cargo vet` or by hand, or switch to a pinned Zed
git revision (Q4).

### D3. Do not copy GPL or AGPL code (accepted)

Zed's `workspace`, `ui`, `theme`, `settings`, `keymap_file`, `editor`,
`markdown` and most other crates are GPL-3.0-or-later. The other GPUI
Matrix clients are GPL-3.0 (theGrid, Huddle) or AGPL (Rivet). Read them
for design, and write kyubi's code independently. Apache-2.0 Zed crates
(`gpui`, `gpui_tokio`, `sum_tree`, ...) and gpui-component (Apache-2.0)
may be vendored with their notices. Kyubi's own licence is undecided
(Q2). Choosing GPL-3.0 would not remove this rule until the licence is
actually chosen.

### D4. matrix-sdk 0.20 with matrix-sdk-ui, one `Client` per account (accepted)

Every account is a separate `matrix_sdk::Client` with its own store
directory, store key, HTTP client and sync service. matrix-sdk has no
process-global mutable state outside tests, and Element X Android has
shipped this model for live multi-account since v26.10.0. The UI uses
matrix-sdk-ui's `SyncService`, `RoomListService`, `Timeline`,
`ThreadListService` and `SpaceService`. Pin crates.io releases, not git
`main`.

### D5. Tor in a helper process with its own workspace (accepted)

`kyubi-tor` is a separate binary in a separate Cargo workspace (`tor/`).
The GUI spawns it, reads its listening port and bootstrap status from
its stdout, and restarts it if it exits. Reasons:

- arti-client 0.48 and matrix-sdk 0.20 cannot share a Cargo graph. Their
  `libsqlite3-sys` versions both declare `links = "sqlite3"`.
- arti may call `exit(1)` when the consensus marks its version obsolete.
  In a helper, that takes down the bridge, not the window.
- reqwest cannot accept an arti stream as a connector, so a SOCKS hop is
  needed in any case.

Revisit when arti releases its widened rusqlite range (merged on arti
main 2026-11-26), but keep the helper for the second reason (Q6).

### D6. Tor is opt-in per account and fails closed (accepted)

An account with network policy `tor` or `tor-external` never makes a
request outside the SOCKS path. If the bridge is down, requests fail,
and nothing falls back to a direct connection. DNS resolution happens at
the proxy (`socks5h`). Each account gets its own isolated arti client,
through per-account random SOCKS credentials, so no two accounts share a
circuit. Details are in
[privacy-and-security.md](privacy-and-security.md#tor).

### D7. No identifying device names, user agents or file names (accepted)

The default device display name is `kyubi`. A user may pick a name from
the verified generator, a fixed word list, or type one with the spec's
warning that device names are public. The User-Agent is `kyubi` with no
version or OS. After an OAuth login, kyubi renames the device at once,
because the authorization server may have derived a name from the
browser. File, directory, keyring and log names use `acct-id`s, never
MXIDs or room IDs.

### D8. The workspace is a verified layout tree; GPUI renders it (accepted)

The layout is a pure data structure in `kyubi-core::layout`: a flat
arena of splits and tab groups with generational IDs. Verus proves that
every edit (`split`, `close`, `move`, `swap`, `resize`, `focus_move`)
preserves well-formedness and never loses a panel. `kyubi-ui` reconciles
the tree into GPUI entities each frame it changes. Directional focus
moves are computed on the tree's own integer geometry, not on pixels.
gpui-component's dock widgets are not the source of truth
([ui-and-keyboard.md](ui-and-keyboard.md#the-layout-tree)).

### D9. Settings: Rust types are the single source of truth; files are lossless (accepted)

Each setting group is a Rust struct with `#[derive(Setting)]`. It
generates the schema, with doc comments as descriptions, and the
metadata (max scope, merge kind, sync, tags). The resolver that combines
scopes lives in `kyubi-core` and is verified. JSONC, YAML and TOML are
equal citizens. Edits from the UI preserve comments and formatting in
all three. If one round-trip turns out unsound, its format becomes
read-only in the UI rather than lossy (Q8).
[configuration.md](configuration.md) has the design.

### D10. Feature modules are crates with a gated trait object (accepted)

Every feature beyond the core timeline is a `kyubi-feature-*` crate
implementing `FeatureModule`, registered with `inventory`. That includes
threads, spaces, polls, image packs, location and calls. Each module is
gated on build, user flag, the server (per account) and the room. The
timeline's event filter and renderer registry are composed from the
active modules. Unknown events always render through a generic fallback
([features-and-mscs.md](features-and-mscs.md)).

### D11. Accounts must not be linked by timing (proposed)

Accounts start syncing after independent random delays. Receipts and
typing notices go only from the focused panel's account. No user action
fans out to several accounts in the same instant unless the user
explicitly asks for it, and then with jitter. Reason: two accounts that
act together can be linked by colluding homeservers even when Tor keeps
their circuits apart.

### D12. Room-key sharing between own accounts is opt-in and local (proposed)

Kyubi uses MSC4268 history sharing when one local account invites
another, which is the SDK default. For rooms both accounts already
share, it copies keys in-process from one crypto store to the other,
never over Matrix. It does so only when the verified key-share policy
allows it: both accounts joined, the session marked `shared_history`,
and the user opted in for that account pair and room or space. Keys
received this way are marked in the timeline as decrypted with the other
account's keys. Default: off
([accounts-and-crypto.md](accounts-and-crypto.md#sharing-room-keys-between-own-accounts)).

### D13. Simplified sliding sync required for the first release (proposed)

`SyncService` and `RoomListService` work only against servers that offer
MSC4186. Kyubi discovers support (`VersionBuilder::Discover`) and shows
a clear "server not supported" state otherwise. A `/v3/sync` fallback is
out of scope for the first release (Q7).

### D14. Store encryption always on, with keys in the OS keyring (accepted)

Every matrix-sdk store is opened with a random 32-byte key through
`SqliteStoreConfig::key`. The key is stored in the OS keyring through
`keyring-core` and the platform store crates. Kyubi's own caches are
encrypted with keys derived from it. Where no keyring exists, a
passphrase is used instead, stretched with Argon2id.

### D15. Logic goes in the verified core by default (accepted)

Code that *decides* belongs in `kyubi-core`, inside `verus!`, proved
against a written property. Code that decides computes an answer from
data without I/O, without awaiting, and without calling GPUI,
matrix-sdk, arti or the OS. Shell crates hold only what the core cannot:

- I/O and async orchestration;
- calls into libraries and the OS;
- rendering;
- parsing and serializing file and wire formats;
- conversion between library types and core types at the boundary.

**The placement test.** A function belongs in the core if it could be
written over plain data (integers, strings, `Vec`, enums, structs) once
its inputs were converted. Examples:

- which panel receives focus;
- what a layout edit produces;
- a setting's resolved value;
- whether a feature module's gate is open for a context;
- whether a key may be shared;
- which account a receipt may be sent from;
- the order of a custom room-list sort;
- a startup delay, computed from a random seed the shell supplies;
- whether a notification is shown, and with what content.

The shell converts the inputs, calls the core and carries out the
answer. Where an answer authorizes something, the core returns a
capability token the shell cannot forge, such as the permission to
export a key. The shell's code path then cannot skip the check.

**Exceptions** are only what Verus cannot reasonably prove: pixel
geometry in floating point, text shaping, Unicode tables and other work
delegated to a library, and async control flow. Each class of exception
is listed, with its reason, in [verification.md](verification.md). Code
under an exception is kept as thin as the library allows and is covered
by property tests. "Faster to write outside the core" is not an
exception.

**"Verified" means properly verified.** Each public exec function in
`kyubi-core` has `ensures` clauses that state the property its section
of verification.md names. A function whose `ensures` is trivially true
is a defect, not a proof. `assume`, `admit`, `external_body` and
`assume_specification` appear only in the crate's one
`#[verus::trusted]` module. Adding to that module needs the user's
review, and the commit says so. CI verifies with `--no-cheating`. Do not
move logic out of `verus!` with `#[verifier::external]` or into a shell
crate to escape a hard proof. Leave the hard proof as an open, failing
item, and ask.

Reason: verification only pays off if the logic is actually inside it.
Helpers written in a shell crate for convenience accumulate exactly the
decisions the core exists to get right. The core's boundary would then
be correct and empty.
