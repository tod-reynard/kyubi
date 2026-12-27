# Architecture

Kyubi is a desktop Matrix client in Rust. Its interface is built with
GPUI, for the mouse and the keyboard alike: familiar to anyone who has
used a chat app, and laid out in tiling panels that the keyboard can
drive completely (D200). Several Matrix accounts are online at once in
one window. It has a privacy posture strict enough to route any account
through Tor, a feature-module system for MSCs, and a scoped
configuration system modelled on VS Code's. Its small, pure
decision-making core is formally verified with Verus.

This document is the spine the other design documents hang from. Its
crate names, glossary and decision records are the ones every other
document uses. A change to any of them starts here.

Status: **built in part**, checked 2026-12-18. Milestones M0 to M5 are
done and M6 is under way ([milestones.md](milestones.md)). Every crate
in the crate map exists, the five first-release `kyubi-feature-*` crates
(threads, spaces, polls, pins and reporting) since 2026-12-03, and CI
builds, lints, verifies and tests both workspaces before any commit
lands on `master` ([D93](#decision-records)). A type, function or
command named below is not by that alone built: milestones.md says what
each milestone built, with its evidence, and [TODO.md](../TODO.md) what
is left. Versions were checked on 2026-11-28 and are recorded in
[dependencies.md](dependencies.md); the lockfiles decide them now.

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
| R2 | GPUI layout of tiling panels, optimized for the keyboard, mouse fully optional. Clarified 2026-12-22: and equally a familiar app for someone who uses only the mouse, designed for both from the start | [ui-and-keyboard.md](ui-and-keyboard.md); D200 |
| R3 | Light and dark themes, following the system by default | [ui-and-keyboard.md](ui-and-keyboard.md#themes-and-appearance) |
| R4 | Several accounts live and usable at once (not a switcher), sharing session keys | [accounts-and-crypto.md](accounts-and-crypto.md) |
| R5 | Privacy and security first: no PII in device display names, built-in optional Tor routing, and the rest | [privacy-and-security.md](privacy-and-security.md) |
| R6 | Threads, spaces and modern MSCs, with an architecture that makes new features and MSCs easy to add | [features-and-mscs.md](features-and-mscs.md) |
| R7 | Highly configurable: profiles, scopes (per room or space), defaults, descriptions, editable in the UI and in JSONC, YAML and TOML files, with schema validation | [configuration.md](configuration.md) |
| R8 | An experiment in its own right: how far AI-written, Verus-verified code reaches in a practical application. Kyubi is built to answer that, and records the answer (added 2026-11-29) | D15, D18; [verification.md](verification.md); [verification-ledger.md](verification-ledger.md) |
| R9 | Testing and verification that agents can run or drive themselves, including driving the live app without full computer use (added 2026-11-28) | [testing-and-automation.md](testing-and-automation.md); D19, D22 |
| R10 | Fingerprinting resistance, and a review of anything that reaches a third party for IP leaks, including the real address behind a VPN or Tor (added 2026-11-28) | [privacy-and-security.md](privacy-and-security.md); D16, D20 |
| R11 | Views arranged freely, as in Zed, VS Code or vim, with docks, while still working as a chat client (added 2026-11-28) | [ui-and-keyboard.md](ui-and-keyboard.md); D17 |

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
        core["kyubi-core (Verus)<br/>layout, resolver, gates, key-pool policy,<br/>identifiers, device names, redaction spans"]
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
   local SOCKS5 bridge. It is a separate Cargo workspace, because arti
   and matrix-sdk each bring a SQLite of their own (D5, D761).

## Crate map

All crates live under `crates/` in one Cargo workspace, except
`kyubi-tor`, which lives in `tor/`, a second workspace with its own
`Cargo.lock`.

| Crate | Kind | Holds | Depends on |
|---|---|---|---|
| `kyubi` | bin | Startup, argument parsing, wiring, the tokio runtime, the window; the `kyubi config check\|schema\|defaults\|path\|get\|convert` subcommands | everything below, `gpui_platform` |
| `kyubi-ui` | lib | GPUI views: the workspace (tiling), panels, room list, timeline, composer, command palette, which-key overlay, settings editor, themes, the keymap loader; also the views that feature modules enable but that need its components (thread panel, thread list, space browser) | `kyubi-core`, `kyubi-settings`, `kyubi-matrix`, `kyubi-media` (pictures resized for drawing, D143), `kyubi-decoder` (a module's thumbnails, a theme's pictures and fonts), `kyubi-fonts` (the name of a cleaned font), `kyubi-feature-api`, `gpui`, `gpui-component`, `gpui-base` |
| `kyubi-feature-api` | lib | The `FeatureModule` trait, `Gate`, the renderer, action, keybinding and settings registries, and the widget-kit trait that `kyubi-ui` implements for module renderers | `kyubi-core`, `kyubi-settings`, `kyubi-matrix`, `ruma` types, `gpui`, `schemars`, `serde`, `serde_json`, `thiserror`, `inventory` |
| `kyubi-feature-*` | lib | One feature or MSC each: `threads`, `spaces`, `polls`, `image-packs`, ... | `kyubi-feature-api`, `kyubi-matrix`, and `gpui` directly (its macros expand to literal `gpui::` paths); `kyubi-settings` for a module with settings of its own under its `<id>.` prefix (`#[derive(Setting)]` expands to `::kyubi_settings` paths) |
| `kyubi-matrix` | lib, Verus `verify = true` for a verified island | Account actors, one `matrix_sdk::Client` each; sync, room list, timelines and send queue streamed to the UI as kyubi-owned rows; attachment uploads, each under the core's `AttachmentPermit` after `kyubi-media`'s processing step; the key pool's local decryption requests (D46); device naming; settings-sync account data and its encryption; keyring access | `kyubi-core`, `kyubi-net`, `kyubi-media`, `kyubi-decoder` (every received picture), `kyubi-platform` (the host and OS user names, and `WakeCause` for the wakes of D111), `kyubi-sqlite` (D630), `matrix-sdk`, `matrix-sdk-ui`, `matrix-sdk-base` (for crypto settings types it does not re-export), tokio, `keyring-core` and the platform store crates |
| `kyubi-net` | lib | `make_http_client(EgressPermit)`, carrying out `kyubi-core`'s egress decisions (D16); the Tor helper supervisor; the bootstrap status stream; Tails and Whonix detection | `kyubi-core` (its requests carry the core's `EgressPermit`), `kyubi-platform` (one process starts at a time, D850), `reqwest` with `socks`, tokio |
| `kyubi-settings` | lib, Verus `verify = true` for a verified island | The `Setting` registry, per-scope JSON Schema generation, the JSONC, YAML and TOML adapters (read, validate, lossless edit), file watching, diagnostics, conversion into `kyubi-core`'s layer model | `kyubi-core`, `kyubi-settings-macros`, `schemars`, `jsonschema`, `jsonc-parser`, `toml_edit`, `serde-saphyr`, `yaml-edit`, `notify`, `sha2` (which files a theme's font has, D1006) |
| `kyubi-media` | lib, Verus `verify = true` for a verified island | Attachment processing: decoding, orientation, metadata stripping, re-encoding, thumbnails and blurhash; the `kyubi-core` decision says what is sent | `kyubi-core`, `kyubi-platform` (as `kyubi-net`), `image`, `blurhash` and the format crates in [dependencies.md](dependencies.md) |
| `kyubi-decoder` | lib and bin | The program that decodes one received file in a process of its own and ends (D850), and kyubi's side of it: starting it confined, keeping some ready, asking it and checking what it answers, by `kyubi_core::decoding`'s decisions. It cleans the font files of themes the same way (D1005) | `kyubi-core`, `kyubi-fonts`, `kyubi-media`, `kyubi-platform`, `image` |
| `kyubi-fonts` | lib | Cleaning a font file of somebody else's before the system reads it (D1005): which tables are kept, no program in any glyph, a name that Kyubi gave; and the check of the result, which runs in Kyubi's own process | `fontsan`, `write-fonts` |
| `kyubi-settings-macros` | proc-macro | `#[derive(Setting)]`: the all-`Option` content twin, schema keywords, `inventory` registration | `syn`, `quote` |
| `kyubi-core` | lib, Verus `verify = true` | The layout tree; the settings resolver with space-chain selection and condition-block ordering; gate evaluation; the key-pool policy; Matrix identifier and URI parsers; the device-name generator and typed-name checker; the log redactor's span finder (the logging layer computes the keyed tags it inserts); and every other decision D15 places here | `vstd` only |
| `kyubi-platform` | lib | Every `unsafe` operating-system call outside `kyubi-ui`'s window-handle and clipboard calls (D35): owner-only directory ACLs and their check on Windows, `WerAddExcludedApplication`, opening a text file in the user's editor (D532), `prctl(PR_SET_DUMPABLE, 0)` for `kyubi-tor` on Linux, starting a child process with an explicit inherited-handle list, starting the decoding process, confining it and trying what it can still reach (D850), reading the host name and the OS user name, the resume and network-change notifications that wake the accounts (D111), the hardening of a process (D632), the folders' owners and rights (D633), the locked memory of keys (D639), the system's notices of a locked screen and of sleep (D636), and the badge and the flash of the taskbar button and the Dock icon (D832). `kyubi-tor` uses it too, by path | `windows` (Windows), `libc` (Unix), `objc2-*` (macOS), `zeroize` |
| `kyubi-sqlite` | lib | Page encryption of matrix-sdk's databases (D630, D631): the key of every connection SQLite opens in the process, the refusal of one that has none, and the move of a database that is not encrypted into one that is, each decided by `kyubi_core::database`; the only crate beside `kyubi-platform` and `kyubi-ui`'s calls with `unsafe` | `kyubi-core`, `kyubi-platform` (D639), `rusqlite`, `libsqlite3-sys` (the vendored copy in `crates/`), `blake3` |
| `ashpd`, `zbus-secret-service-keyring-store` | lib, vendored | The calls of the desktop portal that GPUI and kyubi make, and the keyring of Linux and the BSDs, over a connection kyubi gives them (D990); copied from the releases in use, with a function added to each | `zbus` and what upstream uses |
| `gpui_tokio` | lib, vendored | Zed's Apache-2.0 bridge between GPUI tasks and a tokio runtime, copied with its licence notice from the Zed commit that published the pinned `gpui` (D137) | `gpui`, `gpui_util`, tokio, `anyhow` |
| `wiremock` | lib, vendored, tests only | The mock HTTP server under matrix-sdk's `MatrixMockServer`, MIT or Apache-2.0, changed so that its drop cannot hang a test (D337) | tokio, hyper |
| `kyubi-tor` | bin, separate workspace `tor/`, Verus `verify = true` for a verified island | arti `TorClient`, the SOCKS5 bridge, the bootstrap reporter on stdout | `arti-client`, tokio |
| `kyubi-socks` | lib, Verus, in `tor/` | The SOCKS5 subset parser and the credential-to-slot map (a slot is an account's isolated client, or a throwaway or per-destination one) | `vstd` only |
| `kyubi-automation` | lib, dev-only (optional dependency of `kyubi` behind feature `automation`; `compile_error!` without `debug_assertions`) | The automation endpoint (D25): local-socket server, token and discovery file, request routing onto the GPUI main thread, action listing and dispatch, keystrokes, layout and focus readout from `kyubi-core`, the semantic snapshot and idle signal, screenshots, the redacted log ring buffer, fixture-session checks | `kyubi-core`, `kyubi-ui`, `kyubi-matrix`, `kyubi-feature-api`, `kyubi-platform`, `gpui` with `test-support`, tokio, `interprocess`, `serde_json`, `schemars` |
| `kyubi-automation-proto` | lib, dev-only | The automation protocol's request and response types and version, shared by both sides | `serde`, `schemars` |
| `kyubi-ctl` | bin, dev tool | The shell command agents drive kyubi with (D25): launch a dev build on an isolated data root, list and dispatch actions, send keys, snapshot, wait, screenshot, read the log outline, run scripted peers, drive the OS accessibility tree; JSON output. Whether the app has settled is `kyubi-core`'s answer (`settle`); which instance a call uses, whether a `wait` condition holds and whether a dialog blocks are specified there too (`ctl`, 2026-12-07), and `kyubi-ctl` does not ask them yet | `kyubi-automation-proto`, `kyubi-core`, `kyubi-e2e-peer`, `kyubi-platform`, `xa11y`, tokio |
| `kyubi-e2e-peer` | lib, dev-only, `publish = false` | Scripted Matrix peers, homeserver seeding, the fake SOCKS recorder and the leak harness's listeners | `matrix-sdk`, tokio |
| `kyubi-e2e` | tests and the `kyubi-e2e-seed`, `kyubi-leak-probe` and `kyubi-fake-tor` bins, dev-only | End-to-end tests against a throwaway local homeserver; the network-leak harness, its probe and a fake `kyubi-tor` helper | `kyubi-e2e-peer`, `kyubi`; `kyubi-net` with its `leak-harness` feature |

Four shell crates are Verus crates too since 2026-12-07: `kyubi-matrix`,
`kyubi-settings`, `kyubi-media` and `kyubi-tor`. Each sets
`verify = true`, depends on `vstd` at its workspace's pin and has one
trusted module, so that it can hold a verified island
([D18](#decision-records);
[verification.md](verification.md#verified-islands)). Only what is
inside `verus!{}` in them is verified; the rest is the ordinary shell it
was.

The dev-only crates are never part of a release build
([testing-and-automation.md](testing-and-automation.md)); it describes
the release-artifact check (D19's rule, kept by D25).

Feature modules depend on `kyubi-feature-api`, `kyubi-matrix` and
`gpui`, never on each other or on `kyubi-ui`'s internals. They draw with
plain GPUI elements and the widget-kit trait. A module whose view needs
`kyubi-ui`'s timeline, composer or list components has that view hosted
in `kyubi-ui`, and the module's gate enables it. The rule keeps a module
removable by deleting its crate and its line in `kyubi`'s feature list
([features-and-mscs.md](features-and-mscs.md)).

## Runtimes and threads

- **The main thread** runs GPUI: rendering, input, focus, and every
  view's state. Views never block, and they never `.await` a tokio-only
  future directly.
- **The tokio runtime** is one multi-thread runtime that `kyubi` creates
  at startup and hands to `gpui_tokio::init_from_handle`. It hosts the
  Tor supervisor, file watching and what starts and ends accounts.
- **Each account has a tokio runtime of its own** while it logs in and
  while it runs, with two threads. It hosts the account's actor and
  every task and connection of its `matrix_sdk::Client`, and ends with
  the actor, so that nothing of a stopped account goes on
  ([D233](#decision-records), proposed).
- **Account actors.** Each local account is one actor task that owns its
  `matrix_sdk::Client`, its `SyncService`, its `RoomListService` and its
  open `Timeline`s. The UI sends it commands over an mpsc channel. It
  answers with streams of `eyeball-im` `VectorDiff`s and status values.
  Timeline items cross as kyubi-owned `TimelineRow`s, converted by the
  actor, because matrix-sdk-ui's `TimelineItem` cannot be constructed
  outside the SDK and view tests need fakes. A GPUI-side `cx.spawn` loop
  drains each stream, applies the diffs, for example `ListState::splice`
  for a timeline, and calls `cx.notify()`.
- **Background work that is neither** (image decoding, schema validation
  of a large file) runs on GPUI's background executor.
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
rest of the file and writes the file atomically. The store takes the new
values from the text it has just parsed and verified. The watcher
recognises the write by its content hash and ignores it, and reparses
only on edits made outside kyubi. `kyubi-core` resolves the new value
for every affected context, and the subscribers that depend on that key
are notified.

## On-disk layout

Directories follow each platform's conventions through the `directories`
crate (`ProjectDirs` for `kyubi`). Nothing under them is named with an
MXID, a room ID or a homeserver name.

```text
<config>/                        plain text; the user edits it
  settings.{jsonc|yaml|toml}     application scope
  keymap.{jsonc|yaml|toml}       user keymap
  profiles/<name>/settings.*     profile scope
  themes/                        theme files
  schemas/                       generated JSON Schemas: application, profile,
                                 account (space and room as $defs), policy,
                                 keymap, theme
  policy.{jsonc|yaml|toml}       optional user lock file (machine policy lives elsewhere)
<data>/
  accounts.enc                   registry: acct-id to label, homeserver, network
                                 policy, order, enabled; sealed (D32)
  accounts/<acct-id>/sdk/        matrix-sdk state and crypto stores, encrypted
  accounts/<acct-id>/media/      kyubi's own encrypted caches
  accounts/<acct-id>/session.enc session, when it does not fit the keyring
  accounts/<acct-id>/rooms.enc   the account's room and space settings; sealed (D146)
  accounts/<acct-id>/settings.enc the account's own settings; sealed (D620)
  accounts/<acct-id>/{rooms,settings}.enc.rejected-N ones that failed to load and the user discarded
  accounts/<acct-id>/settings.lock held while settings.enc is changed; empty
  keys.enc                       passphrase-wrapped keys, where the user chose one or no keyring exists
  keys.enc.old                   the same after a move to the keyring, for a week (D634)
  keys.enc.old.rejected-N        an earlier one that may have the only copy of a key (D634)
  keyring-id                     random id of this installation's keyring entry (D634)
  session/windows.enc            per profile, the layout restored at start, the
                                 layouts saved under a name (D480) and the commands
                                 that had not ended (D682); sealed (D32)
  session/windows.enc.rejected-N a layout file that failed to load, kept for inspection
  kyubi.lock                     empty; the running kyubi holds its lock (D790)
  tor/state/                     arti state (guard selection)
<cache>/
  tor/                           arti directory cache
  accounts/<acct-id>/            matrix-sdk event-cache and media stores; other
                                 disposable caches
  logs/                          opt-in log files, redacted and encrypted (D74)
```

`acct-id` is `acct-` followed by a random UUID. The account key, and the
serialized session where it fits, live in the OS keyring under that ID
and never under the MXID
([privacy-and-security.md](privacy-and-security.md#at-rest)). A
serialized OAuth session may exceed Windows Credential Manager's
2,560-byte limit. It is then written encrypted to `session.enc`, with
only the key in the keyring.

The files kyubi writes that name accounts, homeservers or contexts
(`accounts.enc`, `session/windows.enc`) are sealed under the
installation's state key in the keyring (D32). The files the user edits
stay plain text, and kyubi writes no room ID into them (D146, D480); an
account's settings file may still hold the room tables of before D146.

## Glossary

The terms below are used with exactly these meanings in every design and
implementation document.

| Term | Meaning |
|---|---|
| **local account**, **account** | One logged-in Matrix session on this machine: one user ID on one homeserver, one device, one `matrix_sdk::Client`, identified locally by its `acct-id`. Two accounts may have the same user ID only if the user deliberately logs in twice. |
| **account actor** | The tokio task that owns one account's `Client` and services and talks to the UI over channels. |
| **context** | What a panel, a setting lookup or an action applies to: (account, room), (account, space), (account, room, thread root), or a set of accounts for views such as the navigator's all-accounts view (D38). Rooms are always seen *through* an account. |
| **window** | One OS window. It shows one **active profile** at a time, only that profile's accounts (D37), through that profile's **workspace** (D240). |
| **active profile** | A profile whose accounts run. One is activated at launch and others when the user switches to them; it stays active, shown or not, until the user disconnects it (D134). The accounts of an **inactive** profile do not connect and their stores are closed. |
| **workspace** | What a window shows of one active profile: its regions (the centre and three docks), the layout tree in each, the panels in them and the links between them (D17). |
| **region** | One part of a workspace: the **centre**, a free tiling layout tree, or one of the three **docks** (left, right, bottom), edge regions with their own size in text units that centre-wide operations leave alone (D17). |
| **layout tree** | The verified data structure in `kyubi-core::layout` that each region holds. Its interior nodes are **splits** (an axis, two or more children, integer weights). Its other nodes are **tab groups** (an ordered list of panels, one active). Every panel lives in exactly one tab group of exactly one region. |
| **panel** | A leaf of the workspace: one view instance with its context, for example the timeline of (account A, room R) or a thread of it. |
| **view** | A kind of panel: account list, navigator, room list, timeline, thread, thread list, members, space browser, settings, log, account manager, and the rest. Any view may be placed in a dock or in the centre (D17). |
| **navigation panel** | A panel whose view lists things to open: account list, navigator, space browser, room list, thread list, member list, notifications, search results. It may have a target link and filter links (D17). |
| **navigator** | The navigation panel kyubi browses rooms with (D38): an account rail, space tabs and a room tree, for one account or for every account of the window's profile. |
| **account rail** | The navigator's edge strip of account markers, one per account of the profile; choosing one browses that account (D38). |
| **space tabs** | The navigator's tab bar, one tab per space the browsed account has joined (D38). |
| **room tree** | The navigator's tree of the chosen space's rooms and subspaces; a room in several spaces appears under each (D38). |
| **link** | A relation between panels in a workspace. A *target link* says which tab group a panel opens things into: a navigation panel has at most one, and uses the default target (the most recently focused centre tab group) when it has none; a timeline has one for its threads (its **thread place**). A *filter link* says which panel's selection filters another's contents, such as an account list filtering a room list. Links are data in the workspace, decided by `kyubi-core` (D17). |
| **preview panel** | A panel opened in passing. The next open into the same tab group from the same source replaces it. It becomes an ordinary panel when focus enters it, when it is pinned or moved, or when its navigation panel's target link changes; [ui-and-keyboard.md](ui-and-keyboard.md) has the exact rules. |
| **collapsed group** | A tab group shrunk to a strip at the edge of its split, its weight kept, restored by a key. |
| **start panel** | The panel a centre tab group shows when nothing is open in it: recent contexts and the main keys. It is never the only thing keeping a dock alive. |
| **new-tab panel** | A panel listing everything that opens in a tab (the profile's rooms and the other views), with a filter; what is chosen opens in its place. `secondary-t` and the split keys open one. It is not a start panel and not a navigation panel (D104, D105, D112). |
| **focus** | The one panel that receives keystrokes. It is also the context that receipts and typing notices may be sent from (D11). |
| **interface zoom** | The percentage everything in a window is drawn at, `appearance.zoom` (D170). Not a *zoomed* tab group, which fills the window while the others are hidden. |
| **action** | A named GPUI action, `namespace::Name`, optionally with JSON arguments. It is what a key binding, a palette entry or a menu item invokes. |
| **key context** | A GPUI key-context identifier on the element tree (`Workspace`, `RoomList`, `Timeline`, `Composer`, ...). Bindings are matched against it. |
| **scope** | One configuration layer: `default`, `application`, `profile`, `account`, `space`, `room`, `session`, `policy`, in increasing precedence ([configuration.md](configuration.md#scopes)). The `policy` scope has three sources, in increasing precedence: the user's lock file, the machine policy file, and **derived policy values** computed in memory (for example `network.require_tor` on Tails or Whonix, `features.calls` off for Tor accounts), so no file can loosen a derived value ([Q374](open-questions.md#for-the-user)). |
| **preset** | A named group of room settings that rooms, spaces and accounts can use (D146, not built). Not the keymap's `keymap.preset`. |
| **condition block** | A key such as `"[dm]"` or `"[encrypted]"` inside a scope's file, holding overrides that apply where the condition holds. It is the analogue of VS Code's `"[python]"`. |
| **max scope** | The narrowest scope at which a setting may be set. A value written at a narrower scope is ignored with a diagnostic. |
| **merge kind** | How a setting combines across scopes: `replace`, `deep-merge`, `union`, or `tighten-only` (a narrower scope may only move the value toward the safe end of its order). |
| **feature module** | A crate implementing `FeatureModule`. It contributes event types, timeline renderers, actions, key bindings, settings and composer commands for one feature or MSC. |
| **gate** | The four checks a feature module passes before it is active for a context. They are *build* (compiled in), *flag* (enabled by setting), *server* (per account: spec version, then the `.stable` and unstable `unstable_features` flags, `/capabilities`, and the account's network policy), and *room* (room version or state). Gate evaluation is a `kyubi-core` decision. |
| **safety order** | For a security- or privacy-relevant setting, the order of its values from safest to least safe. A `tighten-only` merge and an untrusted layer may only move along it toward the safe end ([configuration.md](configuration.md)). |
| **untrusted layer** | A layer whose contents other people can influence: a space layer the user has not pinned, and condition blocks whose facts come from room state other members control (such as `[public]` or `[encrypted]`). It can only tighten settings that have a safety order. |
| **row**, `TimelineRow` | Kyubi's own representation of one timeline item, converted from matrix-sdk-ui's by the account actor. It is what views, renderers and test fakes see. An item in the room list is an **entry**, not a row. |
| **network policy** | Per account: `tor` (embedded helper), `tor-external` (user's SOCKS endpoint), `proxy` (user's proxy, not anonymous), or `direct`. |
| **key pool** | Decrypting locally, with the keys of another signed-in account of the same profile, an event that an account cannot decrypt itself. The other account's own client decrypts it, the result is shown in the requesting account's timeline with a **shared-key badge**, and no key is copied between accounts (D46, [accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)). It replaces the **key share** of D12, which copied Megolm sessions from one crypto store into another and is superseded. |
| **verified** | Proved by Verus against a written specification. Tests passing is "tested", never "verified". |
| **selection indicator** | The short bar or rule that marks the selected item of a list or rail: beside a selected space or room, under a selected account, over the active tab. |
| **selection ring** | The ring that marked a selected account's or space's avatar in the rails until D127 removed it there; a selected avatar is marked by its selection indicator alone. Never the focus ring, which marks keyboard focus. |
| **accent bar** | The bar at the left edge of a room's title bar and of a composer, in the colour of what it belongs to; it marks whose it is, not what is selected. |
| **identity colour** | The colour an account, room, space or person takes from its ID through the theme's hashed palette (D106, D116). |

## Decision records

Each record has an ID, a status and its reason. **Accepted** means the
design depends on it. **Proposed** means it is the recommendation, open
to revision before code depends on it. **Open** questions live in
[open-questions.md](open-questions.md). Superseding a record means
marking it superseded and adding a new one. Records are never silently
rewritten. During the first design session (2026-11-28 and 2026-11-29)
some accepted records were refined in place before any code depended on
them. From the commit that added this sentence on, the rule binds
without exception.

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

### D2. GPUI from the gpui-pre snapshot that gpui-component pins, behind a facade (superseded by D137 on 2026-12-21)

Depend on `gpui-component` 0.11 and on
`gpui = { package = "gpui-pre", version = "=0.3.14" }`, exactly the
snapshot it pins. Bump only when gpui-component bumps. Only `kyubi-ui`
uses gpui-component and gpui-base. Feature crates and
`kyubi-feature-api` use plain `gpui` through the workspace alias, as its
macros require. Moving to a git dependency on `zed-industries/zed` later
is then a change to the alias and to `kyubi-ui`'s component imports.

Reason: the official `gpui` crate on crates.io (0.2.2, 2025-10-22) is 13
months stale. It lacks AccessKit and `ListState::set_follow_mode`.
gpui-component supplies the input, dock data model, lists and
accessibility work kyubi would otherwise write first. The cost is supply
chain: `gpui-pre` is republished weekly by one person without trusted
publishing. Before a public release, verify the snapshot's commit
against upstream with `cargo vet` or by hand, or switch to a pinned Zed
git revision (Q4).

### D3. Do not copy GPL or AGPL code (superseded by D21 on 2026-11-29)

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

### D7. No identifying device names, user agents or file names (superseded by D23 on 2026-11-29)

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

### D9. Settings: Rust types are the single source of truth; files are lossless (accepted; YAML clause superseded by D40 on 2026-12-01)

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
active modules. An event no module claims renders through a generic
fallback, unless it is an SDK aggregation (an edit, a reaction) or
protocol traffic the design deliberately hides. That needs a third term
in the composed filter, because matrix-sdk-ui's `default_event_filter`
drops unknown message-like types
([features-and-mscs.md](features-and-mscs.md)).

### D11. Accounts must not be linked by timing (proposed; between profiles replaced and within a profile made optional by D134 on 2026-12-22)

Accounts start syncing after independent random delays. Receipts and
typing notices go only from the focused panel's account. No user action
fans out to several accounts in the same instant unless the user
explicitly asks for it, and then with jitter. Reason: two accounts that
act together can be linked by colluding homeservers even when Tor keeps
their circuits apart.

### D12. Room-key sharing between own accounts is opt-in and local (proposed; local copy superseded by D46 on 2026-12-02)

Kyubi uses MSC4268 history sharing when one local account invites
another, which is the SDK default. For rooms both accounts already
share, it copies keys locally from one crypto store to the other, never
over Matrix. With matrix-sdk 0.20 the only public route is an encrypted
export file, written to an owner-only directory with a passphrase held
only in memory, and deleted after import (Q15). It does so only when the
verified key-share policy allows it: both accounts joined, the session
marked `shared_history`, and the user opted in for that account pair and
room or space. Keys received this way are marked in the timeline as
decrypted with the other account's keys, from kyubi's own ledger,
because the SDK keeps no forwarder for file imports. Default: off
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

### D16. Every egress path is inventoried and decided by the core (accepted)

Every way kyubi sends data off the machine is listed in the egress
inventory in [privacy-and-security.md](privacy-and-security.md). For
each path the inventory records its destination class (the account's
homeserver, another homeserver reached through it, a third party, or the
operating system), what it reveals, and how each network policy routes
it. Whether a request may leave, and by which route, is a `kyubi-core`
decision (`kyubi-core::egress`). Its inputs are the account's network
policy, the destination class, the transport (TCP or UDP), the settings
in force, and the stage (onboarding before an account exists, or a
running account). Its answer is an `EgressPermit` that `kyubi-net`
requires to build or use a client. `kyubi-net` carries the decision out.
Verus proves the decision's safety properties: an account with a `tor`
or `tor-external` policy is never routed directly, UDP is never allowed
for those policies, and no third-party destination is reached unless its
setting is on for that context.

Paths to the account's own homeserver need only their inventory row. A
feature that contacts any host other than the account's own homeserver
passes the third-party egress review in
[privacy-and-security.md](privacy-and-security.md) before it is merged.
The review requires that:

- the feature is off by default;
- its requests go through `kyubi-net` under the account's network
  policy;
- over Tor, each third-party destination gets its own isolation token;
- it states what the third party learns, including the real address
  behind a VPN or Tor (WebRTC ICE candidates, IPv6, DNS, UDP);
- it adds its row to the inventory.

Content leaves too, and the same review covers it: attachment metadata
such as EXIF location, local file names, fallback text in the UI's
language, and times that reveal the timezone.

Reason: a privacy client fails through the feature nobody thought of as
networking: a link preview, a GIF search, a map tile, a call. Making
egress a single verified decision, behind a mandatory review, means a
new feature cannot quietly add a path.

### D17. Docks at the edges, a free centre, and links between panels (accepted)

A workspace has two kinds of region.

- **Docks.** A window has a left, a right and a bottom dock. Each dock
  holds a tab group or a small layout tree of its own, for example
  spaces stacked above rooms.
  - A dock's size is its own, measured in text units (a list's width,
    not a share of the window), and window resizes and centre edits
    leave it alone.
  - Centre-wide operations skip docks: equalize, rotate, close-others
    and moving focus across the centre. Zoom hides the docks until
    unzoom.
  - Content opened from a navigation panel never lands in a dock, unless
    the user links it there on purpose.
  - Each dock can be shown, hidden or set to auto-hide from the
    keyboard.
- **The centre.** A free tiling layout tree: any splits, any tab groups,
  two chats side by side, panels merged into tabs and split out again.

What the user may arrange freely is *which views go where*. Every view
can live in a dock or in the centre. This includes the account list,
space list, room list, thread list, member list, search results and
timelines. Any panel moves by keyboard between the centre and any dock,
and within a region it can be split, merged into a tab group, split back
out, collapsed, zoomed or moved to another window. A view may have
several panels at once, for example a room list per account. No view is
required: the command palette and the quick switcher reach everything in
any layout. The default layout puts the space and room lists in the left
dock and a timeline in the centre.

What keeps a free arrangement working as a chat client is **links**.

- A navigation panel has a *target*: the tab group where what it opens
  lands. With no explicit target, that is the most recently focused tab
  group in the centre.
- A navigation panel may also drive other panels' *filters*. Selecting a
  space filters a linked room list, and selecting an account filters
  both.
- Links show in every panel's header and are re-pointed from the
  keyboard.
- Opening a context that is already open focuses its panel rather than
  duplicating it.
- A panel opened only to glance at stays a *preview*: the next open
  replaces it, until the user interacts with it.
- Threads open beside their timeline and reuse that place.

The regions, the layout trees in them, the link graph and the opening
rules are `kyubi-core` data and decisions (D8, D15). Verus proves
several properties of them:

- every panel lives in exactly one region and one tab group;
- moves between regions lose no panel;
- centre-wide operations do not change docks;
- filter links have no cycles;
- no link dangles when its target closes. The link moves to the target's
  nearest surviving neighbour, or is cleared.

[ui-and-keyboard.md](ui-and-keyboard.md) has the design and
[verification.md](verification.md) has the properties.

Focus moves across the centre never stop in a dock. A move off the
centre's edge may step into the dock on that side, and a dock is
otherwise reached by its own keys. When a preview ends, and which tab
group counts as the most recently focused when the default target is
resolved, are rules in [ui-and-keyboard.md](ui-and-keyboard.md).

Reason: freedom only feels good if each region behaves the way its
contents want. A file tree in an ordinary vim split shows the failure.
NERDTree pins its own width (`winfixwidth`, which `CTRL-W =` respects),
but `:only` still closes it, and opening a file can replace the buffer
inside the tree's window. Vim had no guard against that until
`winfixbuf` (patch 9.1.0147). Docks give lists a stable home without
fixing which lists go there. Links keep a moved room list knowing where
rooms should open.

### D18. Verification reaches as far as it can, and its limits are recorded (accepted)

Kyubi is an experiment in how far AI-written, Verus-verified code
reaches in a practical application (R8). The scope of verification is
therefore set by what Verus can express, not by what is cheapest. D15 is
never narrowed to save effort.

- **The pure core first.** Every decision that can be written over plain
  data lives in `kyubi-core` and is verified (D15).
- **Then verified islands.** Beyond the core, agents also try
  *verified islands*: synchronous kernels inside shell crates that touch
  library types. Examples are timeline merging and local-echo
  reconciliation in `kyubi-matrix`, the SOCKS handshake in `kyubi-tor`,
  and conversions between wire or file formats and core types in
  `kyubi-settings`. An island describes the library calls it makes with
  `assume_specification` or `external_type_specification` in its crate's
  trusted module. Each such assumption is listed in the verification
  ledger, so every result states exactly what it rests on. An island
  that will not verify is not deleted. It stays as ordinary code with
  its attempt recorded.
- **Shells are written sans-IO.** Async code keeps every `.await`, task
  and timeout. The logic between two awaits is a synchronous step
  function: the input that just arrived and the current state go in, and
  the next state and the actions to perform come out. `rustls` and
  `quinn-proto` are built the same way. A step function is what a core
  function or a verified island can take over, and it can be tested
  without a network. Await ordering, cancellation and races stay in the
  async shell, where Verus cannot follow them, and are tested
  ([testing-and-automation.md](testing-and-automation.md)).
- **Failures are data.**
  [verification-ledger.md](verification-ledger.md) gets one entry per
  component or attempt, written by the agent that did the work. Each
  entry records:
  - exec and proof line counts;
  - agent time and number of attempts;
  - human-written skeletons needed;
  - unsupported Verus features met, and the workaround or the stop;
  - trusted assumptions added;
  - what broke on each Verus upgrade;
  - what was left unverified, and why.
- **The boundary is maintained.** Code left unverified on purpose is
  listed by exception class in [verification.md](verification.md). The
  list is the experiment's map of where verification stopped.

Reason: the owner's question is what AI can build with Verus, on the
theory that Verus is the most practical choice for formally verifying a
real application. A pilot that narrows the scope when proofs get
expensive would answer a different question. Honest records of the
failures are as much a result as the proofs.

### D19. Agent-drivable automation is a dev-only, feature-gated MCP endpoint (superseded by D25 on 2026-11-29)

Kyubi's code is written by coding agents, so an agent must be able to
drive the running application and read its state without screenshots and
coordinate clicks. Kyubi provides this through a crate,
`kyubi-automation`, compiled into development builds of the `kyubi`
binary behind the cargo feature `automation`, and through an MCP server
that agents register as a tool.

- **Dev-only.** The crate fails to compile without `debug_assertions`.
  Release artifacts are built with `-p kyubi` alone, so no dev crate's
  features are unified into them. CI checks every release artifact: the
  release feature set contains no dev crate and neither GPUI's
  `test-support` nor matrix-sdk's `testing`, and a sentinel string that
  endpoint code which always runs returns to its client is absent from
  the binary.
- **Opt-in at run time.** The endpoint starts only with
  `KYUBI_AUTOMATION=1` and an isolated configuration, data and cache
  root, and refuses the user's default directories. Credentials live in
  a file-backed fixture store inside that root, never the OS keyring.
- **Harness homeservers only.** In a dev build on an isolated root, the
  core's account-start decision receives the harness allowlist: it
  admits the harness's `http://` homeservers and refuses every other
  homeserver, so the app cannot be driven to log in to a real server.
  This is a `kyubi-core` decision under D15.
- **Local and authenticated.** It listens on a per-user local socket (a
  named pipe admitting only the current user on Windows, a Unix socket
  inside a 0700 directory elsewhere) or, only where that is impossible,
  on `127.0.0.1`. Every connection presents a 256-bit random token from
  an owner-only discovery file, and the server checks the peer's
  credentials where the transport provides them. Loopback HTTP validates
  `Origin`, as the MCP specification requires. The endpoint is safe
  against other users and remote hosts; it trusts the user's own
  processes while it is enabled, because any process running as the same
  user can read the discovery file.
- **Actions are the interface.** Tools list GPUI's action registry with
  its schemas, dispatch actions by name with JSON arguments, send
  keystrokes through the real keymap, read the core's regions, layout
  trees, links and focus, read panel view models, return a semantic text
  snapshot built from kyubi's own view models, wait for idle, tail the
  redacted log, take window screenshots where the platform allows, and
  control fixture accounts on a local test homeserver. Every behaviour
  in kyubi is reachable through a named action, and a test enforces that
  every action is documented and buildable.
- **Reviewed as egress (D16).** What the endpoint returns leaves the
  process and may reach the agent's model provider. It has a row in the
  egress inventory. This record amends fail-closed rule 5 in
  privacy-and-security.md, a detail of D6, which says that only
  `kyubi-net` opens sockets: the endpoint's listening local socket is an
  exception, limited to the `automation` feature. D6 itself is
  unchanged. Identifiers become automation aliases and text is redacted
  by default. Unredacted text, screenshots and the OS accessibility
  tools are allowed only when every account in the automation session is
  on the local test homeserver; whether a field may be revealed is a
  `kyubi-core` decision.

The OS accessibility APIs (UI Automation, AT-SPI, AX through GPUI's
AccessKit bridge) are a second, black-box channel that needs no endpoint
and also tests kyubi's accessibility.

Reason: the keyboard-only design already makes GPUI's self-describing
action registry a complete command interface, so exposing it costs one
small crate. Driving the real binary lets an agent check its own work
end to end, as browser tools let agents check a web application.
Compiling the endpoint out of release builds, binding it locally behind
a token, and redacting by default keep a debugging tool from becoming a
way to read a user's messages. See
[testing-and-automation.md](testing-and-automation.md#live-automation-of-the-running-app).

### D20. No implicit network configuration (accepted)

Kyubi never takes a proxy, resolver or route from the environment or the
operating system without being told to. An account's network policy says
exactly how its traffic leaves:

- `tor` and `tor-external` clients get exactly one `Proxy::all` to their
  SOCKS endpoint.
- A `proxy` client gets exactly one `Proxy::all`, built from the URL the
  user entered.
- Every other client calls `no_proxy()`, so reqwest's environment and
  system proxy lookup never applies. reqwest's `system-proxy` feature is
  banned in `deny.toml`.

Environment variables such as `TOR_SOCKS_HOST` may pre-fill the
onboarding form, never change a running account. A later "use the system
proxy" option would read the OS setting in kyubi code and pass an
explicit `Proxy::all`
([privacy-and-security.md](privacy-and-security.md)).

Reason: a proxy picked up silently from `HTTPS_PROXY` or the OS can
route a Tor user's traffic around Tor, or a direct user's traffic
through a stranger, and nothing in the UI would show it.

### D21. Kyubi is GPL-3.0-or-later; GPL code may be reused (accepted)

Supersedes D3. The owner accepted GPL, and then AGPL, on 2026-11-29
(Q2). Kyubi is licensed GPL-3.0-or-later, the licence of Zed's GPL
crates, and the repository carries the licence text in `LICENSE`.

- Code from GPL-3.0-or-later sources may be copied, adapted or depended
  on, with its copyright and licence notices kept and its origin
  recorded where it lands. These sources include Zed's `ui`, `theme`,
  `picker`, `command_palette`, `which_key`, `markdown`, `settings` and
  `workspace` crates, and the GUI Matrix clients theGrid and Huddle.
- Permissively licensed code (Apache-2.0, MIT, BSD) is used as before,
  with its notices.
- AGPL-3.0 code, such as the GPUI Matrix client Rivet, may also be
  reused (owner, 2026-11-29). GPLv3 section 13 allows the combination.
  Parts adapted from AGPL sources keep their AGPL notices, and AGPL's
  network clause covers them. For a desktop client used locally that
  clause rarely applies, but the origin record makes it traceable.
- GPL-2.0-only code cannot be combined with GPL-3.0 and is not used.
- `deny.toml`'s licence allow-list follows this record
  ([dependencies.md](dependencies.md)).

Which Zed crates are worth adapting or depending on is a separate
question. Zed's crates are not on crates.io, they are coupled to Zed's
application crates, and they need GPUI at Zed's commit rather than the
`gpui-pre` snapshot of D2 (Q4).

Reason: refusing GPL closed off the largest body of GPUI code that
exists, with no benefit the owner wanted.

### D22. Logs are structured, redacted, and readable by agents without values (proposed)

Every log record is a `tracing` event with a stable event name and typed
fields, recorded inside per-account spans keyed by `acct-id`.

- **Stable names.** Event names are written-out string constants, and
  tests pin them, so a regression is visible and the names are safe to
  show.
- **JSON Lines output.** The sink writes one JSON object per event:
  time, level, target, event name, span fields and fields. Every value
  passes through the verified redactor first (D15), and nothing is
  written to disk unless `privacy.logs.to_file` is on. When on, log
  files on disk are encrypted at rest and `kyubi logs` authenticates
  through the active key storage ([D74](#decision-records)).
- **An outline for agents.** `kyubi logs` prints, for a log file, every
  record's time, level, event name and the names and types of its
  fields, and none of their values. An agent uses it to find what
  happened, when and where, without reading content. A running
  development build's buffer is read the same way through
  `kyubi-ctl logs` (D25); a release build's is Q113.
- **Values by name, with permission.** A value is shown only when asked
  for by field name (`--show FIELD`), and only with the user's
  permission for the task. `kyubi-ctl logs --show` (D25) needs no
  permission: the endpoint runs only on harness accounts, so its values
  are synthetic
  ([testing-and-automation.md](testing-and-automation.md#gating-dev-builds-only)).
  The same holds for the test harness's own logs. (Clarified 2026-12-15;
  this record had said that the permission applies there too, against
  [privacy-and-security.md](privacy-and-security.md#logs-and-the-verified-redactor).)

This follows the pattern of the owner's den repository, where it has
kept logs useful to agents without exposing their contents.

Reason: agents debug from logs, and kyubi's logs hold identifiers and
message metadata. Names and shapes are safe to read, values are not.
Separating the two lets an agent work alone on most problems and ask
before it reads anything private.

### D23. Nothing on the wire names kyubi (accepted; the key exchange amended by D720 on 2026-12-23, the empty device name by D545 on 2026-12-26)

Supersedes D7. The owner chose, on 2026-11-29, to be as
unfingerprintable as possible (Q69): anything that names kyubi to a
server or a network observer is a strong fingerprint, because few people
run it. Kyubi therefore presents itself as the larger population of
matrix-rust-sdk clients wherever the protocol allows.

- **User-Agent.** Kyubi sends exactly the User-Agent matrix-sdk sends
  when it builds its own HTTP client: `matrix-rust-sdk` at 0.20.0. Kyubi
  sets it explicitly, because `http_client()` bypasses the SDK's
  default. A test compares the value with the constant in the pinned SDK
  source, so an SDK bump that changes it is noticed.
- **Device display name.** Kyubi chooses none. Password and SSO logins
  send no `initial_device_display_name`. Dehydrated devices carry only
  the SDK's own constant name, which every matrix-sdk client shares. If
  an authorization server derives a name from the browser (MAS does),
  kyubi clears it where the server allows (Q12). Where it cannot be
  cleared, the derived name stays and the device view says so. A name is
  set only when the user types one, after the spec's warning that device
  names are public. The verified generator remains for users who want a
  neutral one. Kyubi never sends an empty name, which would itself be
  distinctive. (Since 2026-12-26 the user may ask for one: D545.)
- **OAuth client metadata.** Dynamic registration necessarily describes
  the client to the authorization server. Kyubi sends the minimum the
  server accepts. It never sends a `logo_uri`, and sends a `policy_uri`
  or `tos_uri` only if a server requires one. The residual fingerprint
  has its row in the egress inventory.
- **TLS and HTTP.** Kyubi keeps the TLS and HTTP behaviour matrix-sdk's
  default feature set produces: the same rustls configuration, the same
  `Accept-Encoding`, and no post-quantum or cipher changes of its own.
  This answers Q105. (The key exchange is D720's since 2026-12-23.) CI
  asserts the headers and a ClientHello fingerprint against golden
  values.
- **Protocol surface.** By default kyubi sends no kyubi-specific event
  types, account-data types or unstable identifiers. Features that need
  one, such as settings sync with its namespaced account data (Q18), are
  off by default. Turning one on says in the UI that the homeserver will
  learn the client's name.
- **Behaviour.** Kyubi's privacy defaults (private receipts, typing off,
  presence offline, start-up jitter) can make it stand out among SDK
  clients. Privacy wins over blending in here, and
  [privacy-and-security.md](privacy-and-security.md) records the
  trade-off.
- **Local names.** File and directory names, keyring entries and log
  names on the machine may say `kyubi`. They never leave the machine.
  MXIDs and room IDs still never appear in them.

Reason: a homeserver operator, a Tor exit or a network observer that
sees `kyubi` in a User-Agent or device list can single out a user from a
population of perhaps a few hundred. Matching matrix-rust-sdk's defaults
hides kyubi users among every client built on the SDK.

### D24. Stay on gpui-component and adapt selected Zed code (accepted)

The owner chose option A of Q110 on 2026-11-29. GPUI stays the
`gpui-pre` snapshot that gpui-component pins (D2). Zed's GPL crates are
not taken as dependencies. Kyubi adapts these pieces by copying them
under D21, each with its notice kept and its origin recorded:

1. which-key: the grouping goes into `kyubi-core` (D15), the rendering
   into `kyubi-ui`;
2. the core of `picker`, for the command palette, the quick switcher and
   the other pickers;
3. `keymap_file`'s action-schema generation and binding validation, into
   the keymap loader in `kyubi-settings`;
4. Huddle's rich-text rendering as a reference for the timeline's HTML
   conversion, which belongs in the core or a verified island;
5. Zed's `fuzzy` as the algorithm reference for the core's ranking
   function, rewritten with integer scores;
6. Zed's split-rendering element, only if gpui-base's `resizable` proves
   a worse fit after comparing the two.

Zed's `ui` and `theme` family is not vendored, so kyubi keeps one theme
system. Q4, the supply-chain choice of source for a public build, stays
open. [research/gpl-zed-crates.md](research/gpl-zed-crates.md) has the
evidence.

Reason: everything worth taking from Zed can be adapted onto the
snapshot kyubi already uses, without trading gpui-component's input,
list and accessibility work for Zed's coupling.

### D25. Agents drive kyubi from the shell through `kyubi-ctl` (accepted)

Supersedes D19 on how agents reach the automation endpoint. D19's other
rules are kept: dev-only and compiled out of release builds, opt-in at
run time, harness homeservers only, a local authenticated socket,
actions as the interface, redaction by default, and review as egress.
What changes: the run-time opt-in is the `--automation` flag instead of
an environment variable, the protocol is line-delimited JSON over the
socket instead of MCP over HTTP, and the client is a command rather than
a bridge process. The owner chose this on 2026-11-29 (Q82). An MCP
server would need configuring in every agent harness, would cost context
in every session, and would be unusable from CI scripts. Agents are
already fluent in the shell.

- **The app side** is `kyubi-automation`, as before: in a development
  build started with `--automation`, kyubi serves a small line-delimited
  JSON protocol on a per-user local socket, with a random token in an
  owner-only discovery file.
- **The agent side** is `kyubi-ctl`, a dev-only command. Every
  subcommand connects through the discovery file, does one thing and
  prints JSON. Examples:
  - `launch --fixture <name>` starts or relaunches a dev build on an
    isolated data root;
  - `actions` lists every action with its argument schema;
  - `do <action> [json]` dispatches one;
  - `keys "<keystrokes>"` sends keys through the real keymap;
  - `snapshot` prints the semantic snapshot, the layout and the focus;
  - `wait idle` and `wait <condition>`;
  - `screenshot <file.png>` writes an image the agent can open;
  - `logs` prints the D22 outline;
  - `peer ...` runs scripted Matrix users;
  - `a11y ...` drives the OS accessibility tree.
- **Like Neovim's `--listen`/`--remote`, kitty's `kitten @` and
  WezTerm's `wezterm cli`.** Scripts and tests call the same commands,
  so a recorded agent session replays from a shell.
- **"Headless" has limits.** On Windows the app runs a real window,
  which may be minimized or moved aside; whether screenshots work then
  is Q86. Linux CI runs it under Xvfb. Only GPUI's in-process test
  harness is fully headless.
- **MCP is not built.** If a harness ever needs it, a thin adapter over
  `kyubi-ctl` can be added without changing the protocol.
- **A skill** tells agents that `kyubi-ctl` exists and how to use it,
  once it does.

### D26. A data-root override, flag-only in release builds (accepted)

The owner accepted this on 2026-11-29 (Q83). `--data-root <dir>` points
kyubi's configuration, data and cache directories into one directory.
Development builds also read `KYUBI_DATA_ROOT`, so scripted runs can set
it. `kyubi-ctl launch` passes the flag explicitly and clears the
variable.

- **Release builds** accept only the flag, never the environment
  variable, so nothing can redirect them quietly. While an override is
  in effect they show a visible "portable data root" indicator.
- **The automation endpoint** starts only in a development build given
  `--automation`, an override that carries a harness file, and no stored
  account outside the harness allowlist. Whether it may start is a
  `kyubi-core` decision.  the file-backed fixture credential store in
  place of the OS keyring, and admitting the harness's `http://`
  homeservers through the core's account-start decision (Q74). They
  apply only in development builds, and only under an override that
  carries a harness file.
- **Choosing the directories is a `kyubi-core` decision (D15).** Its
  inputs are the platform defaults, the flag, the environment value
  where allowed, and the build kind.

Reason: tests and agent sessions must never touch real accounts, keys or
settings. A deliberate flag also gives users a portable or second
isolated profile, without letting an environment variable plant a
configuration on them.

### D27. The licence allow-list admits every licence GPL-3.0 can absorb (accepted)

The owner left the choice to the agent on 2026-11-29 (Q111): admit what
is legally permitted, as widely as possible, so kyubi can use what it
needs. This record fills in D21's line on `deny.toml`. `deny.toml`
allows, beside the permissive licences the lockfiles need:

- `GPL-3.0-or-later` and `GPL-3.0-only`;
- `GPL-2.0-or-later`, taken under GPL-3.0;
- `AGPL-3.0-or-later` and `AGPL-3.0-only` (GPLv3 section 13, as in D21);
- `LGPL-2.1-or-later`, `LGPL-2.1-only`, `LGPL-3.0-or-later` and
  `LGPL-3.0-only`. LGPL-2.1's section 3 lets a copy be relicensed under
  the ordinary GPL version 2 "or a newer version" (the licence text on
  gnu.org, read 2026-11-29), so even the `-only` form can be combined
  with GPL-3.0;
- `Unlicense`, a public-domain dedication with a lax fallback licence.
  That the FSF lists it as GPL-compatible is from recall: gnu.org was
  unreachable when this record was written (2026-11-29);
- `MPL-2.0`, whose section 3.3 permits combination with GPL code unless
  a file is marked "Incompatible With Secondary Licenses". cargo-deny
  cannot see that marker, so a new MPL-2.0 crate is searched for it, as
  dependencies.md did for eyeball.

Never admitted: `GPL-2.0-only` and the deprecated `GPL-2.0`, which means
the same (D21); and the GPL-incompatible licences, among them `OpenSSL`,
`SSLeay`, `EPL-1.0`, `CDDL-1.0` and the original four-clause BSD.

cargo-deny matches GNU identifiers exactly, so each form is listed. The
deprecated spellings that mean an admitted form (`GPL-3.0`, "GNU General
Public License v3.0 only"; `AGPL-3.0`; `LGPL-2.1` and `LGPL-3.0`, each
"only"; names from the SPDX licence list's JSON, read 2026-11-29) are
admitted by this record too. They are added to the list when a crate in
a lockfile declares one, since no crate does yet.

The consequence of an `-only` dependency: a `GPL-3.0-only`,
`AGPL-3.0-only` or `LGPL-3.0-only` crate in a shipped binary makes that
binary distributable under version 3 alone, although kyubi's own source
stays GPL-3.0-or-later. A crate under AGPL brings AGPL's network clause
with it, as D21 says. Both are recorded per crate in dependencies.md
when such a crate first appears.

Reason: every licence on the list can lawfully be combined into a
GPL-3.0 binary. Refusing them would close off code without protecting
anything the owner wants, and the forms that cannot be combined still
fail the check.

### D28. The vim-like keymap preset is the default (superseded by D101 on 2026-12-17; the preset removed by D560 on 2026-12-23)

The owner chose it on 2026-11-29 (Q17). `keymap.preset` defaults to
`vim-like`: bare keys such as `j`, `k`, `r`, `e`, `space` and `f` act on
elements that take no text, and `space`-led sequences open the which-key
groups, as the tables in
[ui-and-keyboard.md](ui-and-keyboard.md#default-keymap) give them. The
chord-only `standard` preset stays available as an opt-in; which chords
it gives the `space` actions is Q102.

Reason: the design was written for the vim-like preset, and every action
stays reachable from the palette for a user who never learns the bare
keys.

### D29. The centre is never empty (accepted)

The owner chose it on 2026-11-29 (Q24). The centre always has a tree.
When its last panel goes, a start panel (recent contexts and the main
keys) takes its place, as
[ui-and-keyboard.md](ui-and-keyboard.md#edit-operations) and
[verification.md](verification.md#1-workspace-and-layout-tree) (WF-1,
WF-10, LT-4) already state. Docks may still be empty.

Reason: the layout invariants and their proofs stay as written, and the
user always has something to act on in the centre.

### D30. `kyubi-core` holds one formatting module outside `verus!` (accepted)

The owner chose it on 2026-11-29 (Q26). The orphan rule stops a shell
crate implementing `Debug` or `Display` for a core type, so `kyubi-core`
has one module, `fmt`, outside `verus!{}`, holding only `Debug` and
`Display` impls for core types.

- It holds no logic: an impl writes fields or names variants and decides
  nothing. Anything that chooses what to show belongs in `verus!` or in
  the shell.
- It adds no dependency (`std::fmt` only) and does no I/O.
- Core types carry no Matrix identifiers (they hold interned keys and
  counters), so the output carries none either. A type that ever holds a
  secret or an identifier writes its `Debug` by hand to omit it.
- It is listed with the other code outside `verus!` in
  [verification.md](verification.md#what-is-never-verified).

Reason: mapping every core value into a shell type before it can be
printed duplicates every enum in every shell crate, for no gain in what
is verified.

### D31. The verus skill's proof conventions are kyubi rules (accepted)

The owner chose it on 2026-11-29 (Q32). In `kyubi-core`, `kyubi-socks`
and every verified island:

- `loop_isolation` stays at its default (`true`); a loop invariant
  restates what the body needs;
- no `#[verifier::exec_allows_no_decreases_clause]`, since totality is a
  property of every component;
- no `#[verifier::deprecated_postcondition_mut_ref_style(true)]`;
- a module is ordered as spec model, exec types with `View` and type
  invariant, exec functions, then property lemmas;
- public spec functions are `closed` unless another module must unfold
  them;
- no public trait in a verified crate carries a spec, because the
  API-safety check rejects them; behaviour that varies goes in an enum.

They are rules 12 to 17 of
[verification.md, Proof maintenance](verification.md#proof-maintenance),
and a departure is a defect.

Reason: they are what the skill found to keep proofs stable and
reviewable, and the termination rules protect the totality properties.
(Rule 17's reason, the API-safety check, is replaced by D75's source
scan; the rule stays.)

### D32. Kyubi encrypts the state it writes; files the user edits stay plain (accepted; room and space tables in settings files superseded by D146 on 2026-12-21, accounts' settings files by D620 on 2026-12-23)

The owner chose it on 2026-11-30 (Q22). A file that only kyubi writes
and that names accounts, homeservers, rooms or contexts is encrypted at
rest: the account registry `<data>/accounts.enc`, the session layouts
`<data>/session/windows.enc`, and any later file of the same kind. Each
holds one JSON document sealed with XChaCha20-Poly1305 under the
installation's state key, a random 32-byte key kept in the OS keyring as
`kyubi` / `app/state-key` (or wrapped in `keys.enc` under the passphrase
fallback of D14), with a fresh random 24-byte nonce on every write.
Files the user edits under `<config>` (settings, keymaps, named layouts,
themes) stay plain text with owner-only permissions. The room IDs that
key an account's room tables, and the contexts in a named layout saved
with contexts, therefore stay readable on disk and in copies of it, as
the egress inventory's row 28 records
([privacy-and-security.md](privacy-and-security.md#what-value-level-encryption-leaves-visible)).
*Superseded for named layouts by [D480](#decision-records), 2026-12-22:*
they are sealed with their profile's window.

Reason: nothing but kyubi reads its own state, so it loses nothing by
being sealed, and sealing it keeps homeserver names and open contexts
out of disk copies and backups. Settings stay editable by hand, which D9
depends on.

### D33. The log redactor's categories, known server names and no residue (accepted; placeholder and boundaries superseded by D36 on 2026-11-30)

The owner chose it on 2026-11-30 (Q25). `kyubi-core`'s redactor finds
and replaces:

- user IDs, compliant and historical;
- room IDs with or without a server part;
- room aliases and event IDs;
- `mxc://` URIs;
- the percent-encoded forms of each, as request paths carry them;
- `Authorization` header values and `access_token=` values;
- known server names.

Each match becomes `<kind:tag>`, the tag 4 to 16 bytes of `[0-9a-f]`,
and LR-4 (no residue) is a required property, not a stretch goal.

Known server names are the owner's addition, in place of matching every
hostname-shaped token, which would redact crate names and file names.
The logging layer passes `find` the server names it knows: each
account's homeserver host and the server part of each account's own user
ID. `find` matches a known name ASCII case-insensitively, and only where
neither the byte before it nor the byte after it is a hostname byte
(`A-Z`, `a-z`, `0-9`, `-`, `.`). A known name is used only when it
contains a `.` or is a bracketed IPv6 literal. A single-label name such
as `localhost`, a kind word or an all-hex label could otherwise match
inside a placeholder and break LR-4, so such names are not redacted.
Server names outside the known set are not redacted either.

Reason: the owner wanted homeserver names out of logs without false
positives, and an exact list of the names kyubi itself uses gives that.
The admissibility rule keeps LR-4 provable.

### D34. The log filter comes from a setting and a flag; `RUST_LOG` in development builds only (accepted)

The owner chose it on 2026-11-30 (Q27). The setting `log.filter`
(application scope, in `EnvFilter` directive syntax) gives the filter.
Its default is `info` for kyubi's crates and `warn` for `matrix_sdk*`,
`ruma*`, `reqwest`, `hyper*` and `gpui*`. The launch flag
`kyubi --log-filter <directives>` overrides it for one run, in every
build. `RUST_LOG` is read only in development builds
(`debug_assertions`), where it overrides the setting but not the flag.
No source of the filter can turn the redactor off: a filter removes
records, never the redaction of the ones it keeps (D22).

The owner also asked for launch flags that override settings in general.
A `--set <key>=<value>` flag is planned with the settings work
([TODO.md](../TODO.md)), and `--log-filter` then becomes its shorthand.

Reason: the environment never changes a release build (D20, D26), while
a flag is an explicit choice by whoever starts kyubi.

### D35. Platform calls go through the `windows` crate, in `kyubi-platform` (accepted)

The owner set the criterion on 2026-11-30 (Q28): take the `windows`
crate if it gives more safety or correctness and costs little to
compile, otherwise `windows-sys`. Both were read in the registry on
2026-11-30:

- `windows` 0.62.2's wrappers return `windows_core::Result`, with the
  last error captured inside the wrapper. They take `Option` for
  nullable pointers, typed newtypes for flags and enumerations (for
  example `HANDLE_FLAGS`, `SE_OBJECT_TYPE`), and convert string
  parameters to wide strings.
- `windows-sys` 0.61.2 gives the raw declarations, returning `BOOL`, so
  every error check is written by hand.
- Both are `unsafe` to call.
- gpui-pre 0.3.14 already builds `windows` 0.62.2 with 129 features. The
  few namespaces kyubi adds cost one rebuild of it and its dependents
  when first enabled, and nothing afterwards.

So kyubi uses `windows` at GPUI's major, 0.62, in a new library crate,
`kyubi-platform`. That crate holds every `unsafe` operating-system call
outside `kyubi-ui`'s window-handle and clipboard calls:

- owner-only directory ACLs on Windows, and their check;
- `WerAddExcludedApplication`;
- `prctl(PR_SET_DUMPABLE, 0)` on Linux;
- starting a child process with an explicit list of inherited handles,
  which `kyubi-ctl launch` needs so the child does not hold the caller's
  pipes.

`kyubi`, `kyubi-ctl` and `kyubi-automation` depend on it, and it depends
on no other kyubi crate.

Reason: one small crate is where all such code is audited, and typed
wrappers remove the error-checking mistakes that raw bindings allow.

### D36. The redactor's placeholder is `<kind::tag>`, and known names end at span edges (accepted)

Supersedes D33's placeholder and LR-8's boundary rule, 2026-11-30. D33
made no residue (LR-4) a required property. When it was proved, LR-4
turned out to be false for the design D33 wrote (ledger entry "Log
redactor"). Each change below is needed: reverting any one of them makes
a proof fail.

- **Placeholder `<kind::tag>`.** With `<kind:tag>`, the text `@a !b`
  became `@a <room:TAG>`, and `@a <room:TAG` is a historical user ID
  (localpart `a <room`, server `TAG`). The double colon ends any
  historical localpart before the tag.
- **A known name may start where a span ends.** With known `matrix.org`,
  `@a:b:65535matrix.org` became `<user::TAG>matrix.org`.
- **A known name may end where another match or another known name
  starts.** Otherwise `matrix.orgaccess_token=x` left `matrix.org`
  beside `<secret::TAG>`.
- **A truncation cut moves back** past trailing hostname bytes, `]`, `$`
  and `!`, so a cut never leaves `$<truncated>` or half of a known name.

The categories, the admissibility rule for known names, and LR-4 being
required are unchanged from D33.

Reason: the owner required LR-4; these are the smallest changes under
which it holds. A simpler alternative for the first counterexample,
making every `@` and `#` a span, was not taken because it redacts more
ordinary text.

### D37. Accounts belong to profiles (accepted; cross-window edits superseded by D79 on 2026-12-12)

The owner chose it on 2026-12-01 (the follow-up to Q5 and Q23). Each
account belongs to exactly one **profile**, recorded in the account
registry. Several profiles may run at once in one process, each with its
own windows. A window belongs to one profile and shows only that
profile's accounts; "all accounts" anywhere in a window means all
accounts of its profile.

This replaces configuration.md's earlier model, in which a window chose
a profile and could show any account. Consequences:

- An account's settings resolve with its own profile's layers. The
  special case of account-effect settings that skip the profile layer
  (presence, notification delivery, timezone) is dropped, because an
  account can no longer be seen under two profiles at once. Q23 does not
  arise.
- Q5 (whether an account names its own default profile) is answered by
  construction: the account's profile is the one it belongs to.
- Moving an account to another profile is an explicit registry edit. Its
  panels close in the old profile's windows.
- Edits that carry panels between windows (`open`, `transfer`) must not
  carry an account's panel into a window of another profile. The shell
  holds `AccountHandle`s per profile, so a window cannot address another
  profile's account. A core property stating this for the layout's
  `transfer` is open (TODO.md).
- The profile scope keeps its place in the precedence order (D9,
  configuration.md's scopes).

Reason: the owner's model. An account seen through one profile has one
value for every setting, and accounts kept in different profiles never
share a window, which helps keep them unlinked (D11).

### D38. Navigation: an account rail, space tabs and a room tree (accepted in part)

The owner described it on 2026-12-01 (the follow-up to Q16). It replaces
the merged cross-account room list as the default way to browse.

**Accepted:**

- **The navigator** is one navigation panel, in the left dock by
  default. Its context is one account, or the set of all accounts of the
  window's profile (D37).
- **The account rail** at its edge shows one marker per account of the
  profile. Choosing one browses that account.
- **The space tabs** across its top hold one tab per space the browsed
  account has joined, like a web browser's tab bar.
- **The room tree** below lists the chosen space's rooms and subspaces
  as a tree, like a code editor's file tree. A room in several spaces
  appears under each of them. Where a room is listed is independent of
  which space's settings it inherits (D15, SR-6).
- **Every room entry and every composer names its account.** A room is
  always opened, and a message always sent, through that entry's own
  (account, room) context, so which account is acting is never in doubt
  (D11).

**Proposed** (the owner's "perhaps"):

- Pinned tabs, fixed at the left with an icon and no text: rooms outside
  any space, direct messages, and one listing every space.
- An "all accounts" item on the rail, whose tabs are every space of
  every account in the profile. A room joined by two accounts is listed
  once per account, and every entry carries its account's marker.
- Customization beyond this, in the long run.

**In M3**, an account is shown by its marker (colour and tag,
accounts-and-crypto.md), not its avatar. Avatars need the authenticated
media fetcher, Q73.

The merged room list, its folding of shared rooms
(`room_list.merge_shared_rooms`) and the room-list order across accounts
(verification.md §14, RL-1 to RL-9) are superseded by this record. The
layout's filter links (D17, LT-17, LT-24) stay for other navigation
panels; the navigator needs none inside itself.

Reason: the owner found a list of rooms independent of account messy,
and wants the acting account to be unmistakable, because acting as the
wrong account can link accounts.

### D39. No account data and no settings sync until kyubi has a domain (accepted)

The owner chose it on 2026-12-01 (Q18). Kyubi writes no account data of
its own, and settings sync stays unbuilt until the project controls a
domain to put its namespace under. Settings live in local files only.
The OAuth `client_uri` host, which also waits on a domain, is needed
only when OAuth login is built.

Reason: a namespace kyubi does not control could collide with another
product's, and moving synced data to a new name later is costly.

### D40. YAML is editable from the UI, keeping meaning and comments but not always style (accepted)

The owner chose it on 2026-12-01 (Q118, after Q8). It supersedes D9's
rule that a format failing the lossless round-trip becomes read-only.
YAML files are edited from the UI, and the documentation says plainly
that YAML edits do not preserve style as fully as JSONC and TOML edits
do.

What a YAML edit still guarantees, checked by its own property test in
`just test`:

- re-reading the file gives exactly the expected values, the old ones
  plus the edit;
- every byte outside the edited entry is unchanged, comments included.

What it does not guarantee: that a replaced or new value uses the file's
indentation unit and its flow or block style. Q8's spike showed that
yaml-edit 0.3.6 writes block values with its own two-space indent and as
block style. Kyubi writes the replacement value's text itself, matching
the file's indentation and style where it can, and uses the library to
find the entry. An edit through an anchor, an alias or a merge key is
refused, as before. `yaml-edit` stays a dependency, and
`settings.new_file_format` keeps `yaml`.

JSONC and TOML keep D9's full guarantee.

Reason: the owner judged that formatting differences inside the edited
value matter less than being able to edit settings in the format they
chose. The file's meaning and its comments, the parts that would hurt to
lose, stay guaranteed.

### D41. Kyubi bundles no pluggable transports (accepted)

The owner chose it on 2026-12-01 (Q30). The first release ships no Tor
pluggable transport binary (lyrebird/obfs4, snowflake). A user who needs
one installs it and names its path in `network.tor.transports`, and a
blocked bootstrap links to that setting
([privacy-and-security.md](privacy-and-security.md#tor)).

Reason: bundling means building, verifying and updating third-party Go
binaries for every platform. That can be revisited once there is a
release process to carry it.

### D42. On Windows, kyubi's window is hidden from screen capture by default (accepted)

The owner chose it on 2026-12-01 (Q103).
`privacy.screen_capture.exclude` defaults to `true` on Windows, and
stays `false` elsewhere, where the built-in `private` profile still sets
it. The window is excluded with
`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`, which keeps it out
of Windows Recall snapshots and also blanks it in screen shares and
screenshots the user makes on purpose. The first time that may happen,
kyubi shows a notice saying why and how to turn the setting off. Kyubi's
own automation screenshots render offscreen and are unaffected (D25).

Reason: Recall and other capture tools silently record message content,
and a privacy-first client should not leave that on by default.

### D43. An opt-in IPv4-only setting for direct accounts (accepted)

The owner chose it on 2026-12-01 (Q104). A setting, off by default,
makes `direct` clients connect over IPv4 only, for users whose VPN
tunnels only IPv4. It is an input of the core's egress decision, so the
permit says which address family a `direct` client may use and
`kyubi-net` binds accordingly. `tor`, `tor-external` and `proxy` clients
are unaffected: they only ever connect to their configured endpoint.

Reason: with an IPv4-only VPN, a `direct` account would otherwise leave
over IPv6 from the real address, outside the VPN.

### D44. Tor in the end-to-end harness: a private network, and an opt-in live tier (accepted)

The owner chose it on 2026-12-01 when M4 needed an account to log in
through the real `kyubi-tor` helper. A Tor exit cannot reach a test
server on loopback, so:

- `just e2e` runs a private Tor network made with chutney inside the
  `kyubi-harness` WSL distribution (Linux CI runs it natively). The
  helper's arti is pointed at that network's authorities, and it reaches
  the throwaway homeserver as an onion service or through the private
  network's exit. Nothing touches the public Tor network.
- `just e2e --tier tor-live` is opt-in. Its helper bootstraps on the
  public Tor network, and the test homeserver is reached as an onion
  service. It runs only when someone invokes it. The owner allowed one
  run during M4 to settle Q14 and Q35.

The leak harness keeps the fake helper and fake SOCKS recorder of
testing-and-automation.md, and never starts the real helper.

Reason: the private network tests the real helper offline and
repeatably. The live tier gives real evidence when needed, without
connecting the machine to Tor on every run.

### D45. The harness reaches another Tor network and another helper only through cargo features (proposed)

Proposed on 2026-12-01 by the M4 implementation, under D44 and D20; the
harness code depends on it, and the owner has not reviewed it. Two cargo
features carry the harness's exceptions, and no shipping build enables
either:

- `kyubi-tor`'s `test-network` adds the argument
  `--test-network <file>`, an `arti_client::TorClientConfig` in JSON,
  from which the helper takes its directory authorities, fallback caches
  and the private network's path and address rules. A build with the
  feature refuses to start without the argument, so the harness's helper
  can never fall through to the public network. A build without it has
  no such argument: its network is arti's built-in one. Only
  `e2e/harness/e2e.sh` builds the feature, into a copy kept apart from
  the plain binary.
- `kyubi-net`'s `helper-override` adds
  `kyubi_net::tor::HelperCommand::harness`, which names another helper
  binary and extra arguments: the leak harness's fake helper, and the
  `test-network` helper with its file. Without it the supervisor starts
  only `kyubi-tor` beside the running executable, with the three
  arguments privacy-and-security.md lists. Only the dev-only `kyubi-e2e`
  crate enables it, as it does `leak-harness`.

Reason: D20 forbids a network or route taken from the environment or a
file the user did not choose, and an environment variable or a
configuration file read by release builds would be exactly that. A
feature is absent from the shipping binary, which
`cargo tree -p kyubi -e features` shows.

### D46. Own accounts pool their keys locally; keys are never copied (accepted; always asking superseded by D80 on 2026-12-12)

The owner chose it on 2026-12-02, answering Q21 and Q70. It replaces
D12's local copy between crypto stores; D12's MSC4268 history sharing on
invite stands. Within one profile (D37) the signed-in accounts form a
**key pool**:

- **Keys are never copied between accounts.** When an account's timeline
  holds an event it cannot decrypt, kyubi asks the other signed-in
  accounts of the same profile to decrypt it locally, each through its
  own client: matrix-sdk 0.20's public `Room::decrypt_event` on the
  other account's `Room` for the same room ID. The result is shown in
  the requesting account's timeline with a shared-key badge saying that
  it was decrypted with another local account's keys.
- **Two-way, no opt-in, on by default.** Pooling is two-way among all
  accounts of the profile and needs no per-pair or per-room opt-in. The
  ordinary setting `key_pool.enabled` (bool, default `true`, max scope
  `profile`, editable in the settings editor) turns it off, and a policy
  file may lock it like any setting.
- **Each account's backup stays its own.** Another account's keys never
  enter an account's store, so they never reach its key backup or its
  own MSC4268 bundles, and pooled decryption puts nothing new on the
  wire.
- **Acting on a pooled message asks first.** Replying to, quoting or
  reacting to a message that was decrypted with another account's keys
  asks for confirmation each time, and the confirmation names the risk:
  the room learns that this account read something it could not decrypt
  itself, which can link the accounts. Read receipts are unaffected,
  since an account sends them for messages it cannot read anyway.
- **The backup is downloaded once.** Each account downloads its whole
  key backup once after recovery (matrix-sdk's
  `BackupDownloadStrategy::OneShot`), so pooled decryption never
  triggers a per-message backup fetch on another account. With
  `AfterDecryptionFailure`, `Room::decrypt_event` on account A for B's
  event would fetch from A's backup at the moment the user reads as B,
  linking their timing. The setting `encryption.backup_download`
  (`once`, the default, or `once-and-per-message`; max scope `account`,
  since it is fixed when the account's client is built) adds per-message
  download as a fallback, because another client may write keys to the
  backup later. Turning it on accepts that timing link.
- **A failed history share waits for the user (Q70).** When the MSC4268
  history share that runs before an invite fails, kyubi shows the
  failure with two named actions (D25): retry, or send the invite
  without sharing history, after which the invitee may be unable to read
  earlier encrypted messages. It does nothing without the user's choice.

In the owner's words: "locally all keys are in a single store … two-way
… key backup would still be per-account. and we shouldn't leak account
A's keys from account B, it's just that we can use account A's keys to
decrypt when reading a room as B", and "key-sharing is only about
decrypting events locally". Q21's directional or symmetric opt-in does
not arise, and its Tor acknowledgement and space-binding rule are moot,
because pooled decryption sends nothing.

Reading matrix-sdk 0.20.0 for this record found one SDK path that can
still send a request when a pooled decryption fails on the decrypting
account (an `m.room_key_request`, from the default
`automatic-room-key-forwarding` feature). The owner accepted it on
2026-12-02 ([Q121](open-questions.md#for-the-user)): it is the one
request the decrypting account's own client sends for that session
anyway, and the pool can only make it come earlier;
[accounts-and-crypto.md](accounts-and-crypto.md#the-local-key-pool)
holds the source reading.

Reason: the user who owns both accounts already holds both sets of keys
on this machine, so decrypting with either locally exposes nothing to a
server. Copying did: a copied session reached the target's store and
backup, its homeserver learned session IDs it had no visible way to
receive, and the copy could not be undone (Q9, Q61). Under the pool each
account's server-visible state is what it would be without the pool, and
the one remaining link, acting on a pooled message, asks first.

### D47. Verifying a user with no DM waits for them to join (accepted)

The owner chose it on 2026-12-02, answering Q124. When the user asks to
verify another user and no DM room exists between them, kyubi creates
the DM room itself and shows that it is waiting for the other user to
join, with a cancel action (D25). Only once the other user has joined,
and `m.direct` has come back with a sync, does kyubi send the
verification request into that room.

Reason: against tuwunel v2.1.0, a request sent into a new DM before the
other user joins never reached their matrix-sdk client: its sync after
joining held only its own join. A request sent right after kyubi joined
a DM opened a second DM, because the SDK learns of `m.direct` only from
a later sync ([Q124](open-questions.md#waiting-on-upstream)). Waiting
works on every server and needs no change upstream.

### D48. Calls are never offered to proxied accounts (accepted)

The owner chose it on 2026-12-03, answering Q19. Once a calls module
exists, it is offered only to `direct` accounts. `proxy`, `tor` and
`tor-external` accounts never get calls: `features.calls` is pinned
`false` for them by a derived policy value, and there is no warning
dialog that turns calls on behind a proxy. The calls module still waits
on the libwebrtc exception record that
[privacy-and-security.md](privacy-and-security.md#calls) proposes, which
now covers `direct` accounts only.

Reason: WebRTC media cannot follow an HTTP or SOCKS proxy, so a call on
a proxied account would reveal the real address to the media server, and
offering it would contradict D16 outright.

### D49. Polls and thread subscriptions ship on by default in the first release (accepted)

The owner chose it on 2026-12-03, answering Q20 for the first release.
The two first-release modules that use identifiers no released spec
version contains are enabled by default: polls (MSC3381, the
`org.matrix.msc3381.poll.*` event types) and thread subscriptions
(MSC4306 and MSC4308, unstable endpoints), the latter used only when the
server advertises it. Both remain modules the user can turn off, and
neither sends a kyubi-specific identifier (D23). Later releases decide
Q20 again for their own modules.

Reason: MSC3381 has passed FCP and other clients send its events, so
leaving polls off would hide messages users already receive; thread
subscriptions act only on the user's own subscriptions and only where
the server offers them.

### D50. The chord-only preset gives the common `space` actions single shifted chords (accepted)

The owner chose it on 2026-12-03, answering Q102. The `standard` keymap
preset (D28) has no `space`-led sequences. The common ones (focusing the
docks, opening and saving layouts, settings, the navigator) each get one
`secondary-shift-<letter>` chord, or the platform's own settings chord,
and every other `space` action is reached through the palette. The
letters, which are proposed, are in
[ui-and-keyboard.md](ui-and-keyboard.md#the-standard-preset).

Reason: a leader chord would bring back multi-stroke sequences in a
preset chosen to avoid them; few free letters remain, so only the
frequent actions get one.

### D51. HEIC and AVIF go through the user's own ffmpeg; kamadak-exif re-parses images (accepted; stdin clause superseded by D52 on 2026-12-03)

The owner chose both on 2026-12-03, answering Q106 and Q112. Kyubi
bundles no HEIC or AVIF decoder. To convert one to JPEG it runs the
user's ffmpeg: the one `privacy.attachments.ffmpeg_path` names, or, when
the key is unset, an `ffmpeg` found on `PATH`, which kyubi shows with
its full path and uses only after the user approves it once (the answer
is saved to the key, and `none` stops the question). ffmpeg reads the
file on stdin under the existing whitelists, with `-format_whitelist`
naming only the ISO-BMFF demuxer, and writes PNG to a pipe; kyubi
decodes that with `image` and re-encodes it with its own encoder, so no
metadata of the original can survive. Without ffmpeg, and for `tor` and
`tor-external` accounts while
[Q107](open-questions.md#settled-by-a-test-or-prototype) is open, the
image is offered as a plain file after the review panel lists its
metadata. The independent re-parse of every encoded image uses
`kamadak-exif`; `nom-exif` stays the video reader.

Reason: the decoders on offer were a C library under the LGPL, a C AV1
decoder for AVIF only, or platform codecs with no Linux equivalent,
while ffmpeg decodes both formats and is already an optional, reviewed
process in the attachment path. A second parser, independent of the one
that reads video, keeps one parser's blind spot from hiding a leak in
both.

### D52. ffmpeg reads HEIC and AVIF from a private temporary file (superseded by D637)

Decided on 2026-12-03 from Q126's test, superseding D51's stdin clause;
the rest of D51 stands. ffmpeg cannot decode a tiled HEIF image from a
pipe, and tiles are how iPhones store HEIC. So kyubi writes the
attachment's bytes to a new file in an owner-only directory under its
data root, named by kyubi with no part of the original name, and runs
ffmpeg on that path with `-protocol_whitelist file`,
`-format_whitelist mov`, `-enable_drefs 0`, `-map_metadata -1` and one
frame of PNG written to stdout. The file is deleted when ffmpeg exits,
whatever the outcome. Everything after ffmpeg is unchanged: kyubi
decodes the PNG, runs it through the image pipeline and re-parses the
result with `kamadak-exif`.

Reason: a seekable input is the only one ffmpeg reads a tile grid from.
`file` in the protocol whitelist lets ffmpeg open local paths, so the
format whitelist keeps out every demuxer that follows references (HLS,
concat and the like), and `-enable_drefs 0` keeps the mov demuxer from
opening the external data references a crafted file may name. Whether
these hold against crafted input on Tor accounts is still Q107.

### D53. Without thread subscriptions, kyubi follows the threads the user took part in or was mentioned in, for badges only (accepted)

The owner chose it on 2026-12-03. Where an account does not use MSC4306
thread subscriptions (its server does not offer them, as Synapse does
not by default, or `threads.subscriptions` is off), kyubi treats a
thread as the user's own when the user started it, replied in it, or was
mentioned in it at any time. Such a thread counts in full in its badges
and is listed under the thread list's `Mine` filter, but a reply in it
that mentions nobody does not notify unless `threads.notify` is `all`.
Nothing is sent to the server. The rule is `kyubi-core::thread_rules`
(TH-2, TH-8 and TH-10 in
[verification.md](verification.md#27-thread-rules)).

Reason: on a server with MSC4306, matrix-sdk subscribes the account to a
thread when the user is mentioned in it, so counting mentions keeps the
two cases alike; keeping notifications to what the server and the push
rules decide stops a local reckoning from making kyubi louder than the
server would.

### D54. The account actor answers room-scope settings lookups (accepted)

The owner chose it on 2026-12-03, answering Q128. A setting whose max
scope is `room` (a module's `features.<id>` flag,
`timeline.unsupported_events`) resolves for a room only with the room's
inputs: its ID, its condition facts and its space graph. `kyubi-ui`
holds rooms as `RoomKey`s, so it asks the room's account actor, which
gathers those inputs and has the core's resolver decide; the UI caches
the answer by `RoomKey` and refreshes it when the actor reports that the
room's facts changed.

Reason: no room ID ever reaches `kyubi-ui`, so no view, snapshot,
accessibility label, automation dump or UI log line can carry one; and
the actor stays the one holder of each room's facts, so a lookup never
reads a stale copy.

### D55. Rows a module or the generic fallback draws are selectable (accepted)

The owner chose it on 2026-12-03, answering Q129. The timeline's
selection, and with it view source (`g s`) and the other row actions,
reaches rows a feature module draws (a poll) and rows the generic
fallback draws, each action still gated by its own rule. The core's
`selectable` (KS-35) is changed to admit them.

Reason: view source is the design's first tool for telling the user what
an unsupported event was, and module rows need row actions (voting,
ending a poll) bound to keys like any other row (D25).

### D56. Pinning or reporting a pooled row asks first (accepted; always asking superseded by D80 on 2026-12-12)

The owner chose it on 2026-12-03, answering Q130. Pinning a row the key
pool decrypted puts its event ID in room state every member sees, and
reporting one sends its ID and the reason to the homeserver; either
shows that this account read a message it held no key for. Both ask the
user first, with the same confirmation as a reply (D46), and go ahead
only on the user's choice. Pin and report become `RowAction` variants
that the core's `needs_confirmation` (KS-24) answers.

Reason: the linkage risk is the one D46 asks about for replies,
quotations and reactions, and a pin is more public than any of them.

### D57. A module reaches the views kyubi-ui hosts for it only through typed host requests (proposed)

Proposed on 2026-12-04 by the M6 implementation, after the threads, pins
and reporting modules were built on it (2026-12-03); the code depends on
it, and the owner has not reviewed it. Some module views need
`kyubi-ui`'s own components: the thread panel and the thread list are
timelines and lists with a composer, and the report dialog and the
pinned-events list sit in a timeline panel. Such a view is hosted in
`kyubi-ui`. The module's action handler, installed only where its gate
is open, turns its action into a `HostRequest`, a variant of a closed
enum in `kyubi_feature_api::host`, and hands it with its `ActionCx` to
`host::request`. The `ViewHost` that `kyubi-ui` installs as a GPUI
global carries it out as layout edits and account commands for the panel
the handler ran on, with that panel's account, room and selection, and
answers with a `HostError` that names no identifier. A module that needs
another request adds its variant to the enum.

Reason: a module crate must not depend on `kyubi-ui` (D2 keeps
gpui-component and `kyubi-ui`'s internals out of module crates), and a
view built twice, once in `kyubi-ui` and once in a module, would drift.
A typed request keeps the module's side to its gate and its action, and
keeps the account the panel's own (D11): the host has no "current
account" to fall back on. It rules out a module reaching `kyubi-ui`'s
entities or views directly, requests by string name, a module view that
holds a `matrix_sdk::Client` or a Matrix identifier, and a host that
acts on any panel but the one the handler ran on.

### D58. The account actor keeps a per-account thread memory, sealed under the account's store key (proposed)

Proposed on 2026-12-04 by the M6 implementation, after the threads
module was built on it (2026-12-03); the code depends on it, and the
owner has not reviewed it. D53 counts a thread as the user's own when
the user took part in it or was mentioned in it *at any time*.
matrix-sdk keeps unread counts only, and a mention stops being counted
once it is read, so the account actor remembers, per room and thread
root, two facts once seen: the user participated, and the user was
mentioned. A fact once true stays true. The memory is one custom value
in the account's SDK state store, under the key `threads.memory.v1`,
which names nothing. matrix-sdk-sqlite 0.20.0 keeps custom values as
given, so the value is sealed with the account's store key under its own
purpose label (`Purpose::ThreadMemory` in `kyubi_matrix::storage`), and
is never logged; the log event `account.thread_memory` carries only
whether a write succeeded. Room and event IDs inside it never leave the
actor (`ThreadKey` is what the UI sees). The code is
`kyubi_matrix::account::threads`.

Reason: TH-2 needs "mentioned at any time", which neither the SDK nor
the server keeps without MSC4306 subscriptions, and the account's own
store is where the rest of its room data already lives. It rules out
keeping the memory in a plain file or in the SDK store unsealed, naming
an account, room or thread in the store key or in a log line, sharing
the memory between accounts, and sending it anywhere: nothing of it
leaves the machine (D16). An unreadable value is treated as an empty
memory: what was learnt before is lost, and the actor learns again only
from the events it sees afterwards.

### D59. The navigator's space tabs replace the space list (accepted)

Proposed on 2026-12-04 by the M6 implementation of the spaces module and
accepted by the owner the same day, answering
[Q132](open-questions.md#for-the-user), with a note for later: the owner
may want navigation views to become configurable, so that a user could
set up others, one of them resembling the space list described below.
The tabs' code keeps that open: the space filter and tab order stay core
data and functions over one account's lists, not logic inside the
navigator view, so another view can be built on them. The spaces design
([features-and-mscs.md](features-and-mscs.md#spaces)) still describes a
*space list* view, `SpaceList`, stacked above a merged cross-account
room list, with `spaces::FilterBy`, `ClearFilter`, `NextSpace` and
`PrevSpace`: a space joined by several accounts listed once, and
selecting it filtering the merged room list to the union of each
account's filtered list. Recommended: do not build that view or those
actions. The navigator's space tabs (D38, built M3) are the space list
and the space filter: choosing a tab filters the browsed account's room
tree with the SDK's `SpaceFilter` on that account's room list,
`navigator::NextTab` and `PrevTab` move between spaces, and the pinned
tab of rooms outside any space clears the filter. The illustrative
settings `spaces.bar` and `spaces.merge_across_accounts` go with the
view.

Reason: the space list existed to filter the merged room list, which D38
replaced; built beside the navigator it would be a second way to do what
the tabs do. Its merge by room ID and the union of filtered lists are
the space parts of the merged room list's core functions
([verification.md §14](verification.md#14-room-list), RL-1 and RL-6),
which D38 superseded and which would need a cross-account room identity
the navigator does not: there every entry is one (account, room)
context. It rules out a second space filter beside the tabs, and
filtering rooms of one account by a space another account joined. What
stays open: D38's proposed "all accounts" rail item, whose tabs would be
every space of every account. Whether a space two accounts joined is one
tab there or two is the same question for spaces as
[Q16](open-questions.md#for-the-user) is for rooms; one tab would need
RL-6's union, rewritten for the navigator, as a core function.

### D60. Whether a thread tab replaces the earlier one is a setting (accepted)

The owner chose it on 2026-12-04, answering
[Q133](open-questions.md#for-the-user). The default stays as D17 has it:
with `threads.open_in = "split"` a thread opens in a split beside its
timeline and the next thread reuses that place. With
`threads.open_in = "tab"`, a new setting, `threads.tab_replaces`
(boolean, default `true`, max scope profile), decides whether opening a
thread replaces the timeline's earlier thread tab (`true`) or adds
another tab (`false`). Replacing needs a core layout edit that marks the
inserted tab as the timeline's thread panel, for the verus-prover
(TODO.md, "Threads: the rest of the module").

Reason: tab mode is for users who want threads inside the timeline's
group, and whether they want one thread tab or many is a preference; the
default matches the split mode's single thread place.

### D61. A read-receipt permit names the thread it is for (accepted)

The owner chose it on 2026-12-04, answering
[Q134](open-questions.md#for-the-user). The core's `ReceiptPermit`
([verification.md §9](verification.md#9-sending-account-checks)) names
the thread root when the focused panel is a thread panel, and the main
timeline (no root) otherwise; the shell sends a threaded receipt only
for the thread its permit names.

Reason: with threaded receipts, which thread a receipt marks read is
part of what the receipt says about the user; proving that it is the
thread on screen keeps that inside the core, as SA-1 does for the
account and room.

### D62. Desktop notifications go through GPUI's system notifications (accepted)

The owner chose it on 2026-12-05. kyubi posts OS notifications only
through the pinned GPUI snapshot's `SystemNotification` API (`gpui-pre`
0.3.14: WinRT toasts on Windows, `notify-rust` over D-Bus on Linux,
`UNUserNotificationCenter` on macOS; read in the locked source
2026-12-05), which needs no new dependency and has test hooks
(`shown_system_notifications`). What a notification shows is still the
core's `decide_notification` (verification.md §10). On Windows kyubi
also clears its own toast history itself, through a direct dependency on
the `windows` crate already in the lockfile, on exit and when
notifications are turned off. GPUI's Windows code does not set
`ToastNotification.ExpiresOnReboot`, so that half of the privacy rule
([privacy-and-security.md](privacy-and-security.md#matrix-leak-controls))
stays an open gap until GPUI exposes it.

Reason: one notification path for all three platforms, already in the
dependency graph and testable without a desktop; clearing the history
ourselves closes most of the Windows exposure without a second toast
path. Rejected: a Windows toast path of kyubi's own (meets
`ExpiresOnReboot` too, but a second implementation to maintain), and
recording both gaps (leaves toast text in Windows' database).

### D63. `spaces::AddChild` chooses its room with a picker (accepted)

The owner chose it on 2026-12-05, answering
[Q143](open-questions.md#for-the-user). `spaces::AddChild` opens a
filterable picker over the editing account's joined rooms, chosen by
keyboard like the palette; the account is one the core's
`space_edit_permit` (RL-7, RL-15) admits. No room ID or alias is typed,
and the navigator's selection is not used.

Reason: it works for rooms without an alias, keeps Matrix identifiers
out of a text field, and avoids adding whatever happens to be selected.

### D64. Automation sessions withhold desktop notifications (accepted)

Proposed on 2026-12-05 by the M6 S-wire4 shell work and accepted by the
owner on 2026-12-06. A session whose automation endpoint started (a
development build with the `automation` feature, given `--automation`
and admitted by the core's `automation_may_start`, D25 and AG-1 to AG-4)
delivers no desktop notification to the operating system. It does not
set the process's identity, so nothing is written under
`HKCU\Software\Classes\AppUserModelId` on Windows; it posts nothing
through `show_system_notification`; and it clears no toast history,
since it made none. The window's notifier still asks
`decide_notification` and keeps its records, so `notifications::Open`
works, and the semantic snapshot counts what each session posted and
withheld. Every other session delivers as D62 says.

Reason: `just e2e` and agents' `kyubi-ctl` sessions run on the
developer's own desktop, where a toast would show test messages and a
killed session would leave its toasts in Windows' database. A count in
the snapshot is enough for the harness to see that the decision ran.
Rejected: posting in automation sessions and clearing afterwards (a
killed session never clears), and an environment variable to choose (D20
and D26 keep behaviour off the environment).

### D65. Events older than the session's start do not notify (accepted)

The owner chose it on 2026-12-06, answering
[Q147](open-questions.md#for-the-user). Besides what NT-10 holds back
(everything before an account's first completed sync), an event whose
`origin_server_ts` is older than the session's start does not notify.
This is a change to the core's notification session (verification.md
§10), for the verus-prover.

Reason: with sliding sync the room list fills over several responses, so
the first-sync rule alone lets old events of rooms that arrive later
notify on every login. The timestamp is the sending server's claim; an
event dated in the future by a wrong clock may still notify, which is
the lesser fault.

### D66. An account's mute is the setting `notifications.muted` (superseded by D504 on 2026-12-23)

The owner chose it on 2026-12-06, answering
[Q148](open-questions.md#for-the-user). `notifications.muted` is a new
account-scope boolean setting, default `false`. A muted account posts no
desktop notification and is left out of the badge total (NT-5); its push
rules on the homeserver are not changed, so nothing leaves the machine.

Reason: it keeps mute distinct from do-not-disturb (the session toggle
of `notifications.enabled`) and needs no server-side change.

### D67. A poll vote counts its own queued response and refuses after a failed back-fill (accepted)

The owner chose it on 2026-12-06, answering
[Q150](open-questions.md#for-the-user). The actor computes a vote's
ballot from the poll's related events it holds plus the account's own
response still in the send queue, so a second toggle before the server's
echo keeps the first one's answer. When the poll's back-fill from
`/relations` failed, a vote is refused with a reason in the status line.
Which ballot a vote starts from is a decision over plain data (D15): the
vote-readiness rule is the verus-prover's.

Reason: dropping a quick second toggle's first answer, or voting over a
ballot that may miss an earlier answer, both send a ballot the user did
not mean.

### D68. An event that is not loaded opens in a new panel beside the timeline (accepted)

The owner chose it on 2026-12-06, answering
[Q152](open-questions.md#for-the-user). Jumping from a pinned-events
entry or an "in thread" link to an event the panel's timeline has not
loaded opens an event-focused timeline (`TimelineFocus::Event`) in a new
panel or preview, placed by the layout core's open rules (D8, D17). The
original timeline keeps its live tail and its context.

Reason: a panel's rows keep one meaning, and the user does not lose
their place in the live timeline.

### D69. The session-start rule allows five minutes of clock difference (accepted)

The owner chose it on 2026-12-06, answering
[Q153](open-questions.md#for-the-user). D65's rule holds back an event
only when its `origin_server_ts` is more than five minutes older than
the session's start, so a sending server whose clock runs a little
behind this machine's does not silence new messages. NT-16 changes
accordingly, for the verus-specifier.

Reason: the start comes from this machine's clock and the timestamp from
the sending server's; a small allowance keeps the rule's purpose (no old
backlog on login) without losing fresh messages to clock skew.

### D70. A send that must wait while another waits is refused (accepted)

The owner chose it on 2026-12-06, answering
[Q154](open-questions.md#for-the-user). While a panel holds a send
behind a confirmation, a second send that would also have to wait is
refused, with a reason in the status line; the held send and its dialog
stay as they are. SA-15 (`hold_send`) changes from replacing to
refusing, for the verus-specifier.

Reason: the confirmation the user is reading must not change under them,
and replacing it lost a reply's target.

### D71. Verus work is split between a specifier and a prover (accepted; its models superseded by D89 on 2026-12-16)

The owner chose it on 2026-12-06. Each verified component is first
specified by the `verus-specifier` subagent (Fable 5.2 at `xhigh`): its
properties in verification.md, its spec functions and its exec
signatures with full `requires` and `ensures`, committed as a frozen
spec. The `verus-prover` subagent (Opus 5.5 at `xhigh`) then proves it
and may not change the spec; a spec it believes wrong, or an obligation
that resists three approaches, goes back to the specifier for review.
The ledger records each role's model.

Reason: the specification is where judgement and the experiment's risk
sit (a proof of a wrong spec proves nothing), and Fable's usage is
limited; proof work against a fixed target is where a cheaper model can
be tried, and the ledger will show how far it reaches. Before this, one
Fable `verus-prover` did both, and most runs landed spec and proof in
one commit.

### D72. CI is the gate before master, without pull requests (superseded by D76)

The owner chose it on 2026-12-06. An agent commits locally, runs the
cheap checks (`just quick`, or the Markdown checks for documentation),
pushes the commit to a scratch branch `ci/<task>` and waits for CI on
it. Only when every run passed, and master has not moved, does it push
the same commit to master as a fast-forward and delete the scratch
branch; when master moved it rebases its own commits and tries again,
and when CI fails it fixes the cause in a new commit. Master receives
only commits that passed. ci.yml's `gate` job is the single check that
says so; a repository ruleset requiring it is to be turned on once a
test push confirms GitHub accepts a direct push of a commit that passed
on another branch
([testing-and-automation.md, CI as the gate](testing-and-automation.md#ci-as-the-gate)).
`just check` stays as a recipe, for reproducing a CI failure.

Reason: a local `just check` builds GPUI, matrix-sdk and arti, which
takes tens of minutes and about 10 GB a worktree, on a machine with
little disk and several agents at once; GitHub Actions is free for this
public repository, runs Linux and Windows side by side and keeps warm
caches. Before this, every commit ran `just check` locally and went to
master directly, and CI found what the Windows-only local gate missed
only after the push.

### D73. Accounts restore from their own store, one schedule for all (proposed; the accounts started at launch narrowed to one profile by D134 on 2026-12-22)

Settled on 2026-12-07 (M6 R7-A), answering
[Q71 and Q72](open-questions.md#settled-by-a-test-or-prototype). At
application start the account manager lists every registry entry in
`order`, each in the state the core's `at_restore` gives it (AS-9), and
reads the keys of enabled entries only. The accounts the core puts in
`Starting` get one OS seed each and one `startup_schedule` call (D11,
TM-1 to TM-5); each then waits its delay before anything of it is built.
Its client is built by `build_client` with `Versions::Stored`: the
sliding-sync version comes from the `/versions` answer matrix-sdk keeps
in the account's state store, and the server is asked only when the
store holds none, so an account restores and lists its stored rooms
without the network. `SyncService`'s offline mode is not used. The
registry gains no field.

Reason: the stored answer is the one the SDK itself caches from the
account's own authenticated request, so nothing new is kept and the
registry stays what D32 says; offline mode brings every account back
within about a second, which links them (D11), where one schedule keeps
each start independent. The skill's option of a version kept in the
registry was not needed. When an account whose sync failed starts again
is not decided ([Q227](open-questions.md#for-the-user)).

### D74. Opt-in log files are encrypted at rest, `kyubi logs` authenticates through the active key storage, and in-memory logs share process memory hardening (accepted)

The owner chose it on 2026-12-10. When `privacy.logs.to_file` is on, log
files written under `<cache>/logs/` are encrypted at rest in addition to
passing through the verified redactor (D22, D33, D36); when it is off
(the default), nothing is written to disk. Reading an on-disk log file
with `kyubi logs` authenticates through whatever gate the installation's
active key storage requires (for example, the Kyubi passphrase, macOS
Touch ID, Windows Hello or TPM prompt, or the OS keyring), while keeping
D22's outline-first output (no field values unless `--show FIELD` with
the user's permission). `kyubi-ctl` is a development-only testing
internal (D25, D26) and stays unencrypted over the local automation
socket unless a test is specifically exercising log encryption.
In-memory logs (`LogRing`, the redactor's per-run tag key and
pre-redaction scratch buffers) receive the same memory hardening as the
rest of kyubi (process dump/attach hardening, locked key pages,
zeroization on eviction and clearing on lock).

Reason: redacted plain-text log files still reveal exact millisecond
activity timelines (`time_ms`), per-`acct-id` usage cadence, event
names, numeric and boolean fields, and arbitrary non-identifier strings
emitted by dependencies, which undercuts at-rest metadata protection.
Gating `kyubi logs` on the active key storage matches the protection of
every other state file kyubi writes (D32) without burdening dev-only
`kyubi-ctl` test runs.

### D75. The Verus gate drops `-V check-api-safety`; a source scan keeps the three rules kyubi needs (accepted)

The owner chose it on 2026-12-12, on the advice of the 2026-12-06 audit
([its recommendation 6](audits/2026-12-06-verus.md)). `just verify` and
CI run `cargo verus verify` with `--no-cheating` and without
`-V check-api-safety`, then `scripts/verus-api-check.py`, which reads
every `verus!` block and fails on a public exec function with a
`requires`, a public function that returns `impl Trait`, or a public
trait declared inside `verus!` (verification.md,
[API-safety check](verification.md#api-safety-check)). Those three are
the rules the flag enforced that kyubi's design rests on: a shell cannot
be held to a precondition, and a spec on a public trait would bind
implementations nothing verifies. D31's rule 17 stays, with this scan as
its check.

Reason: the flag is marked experimental in Verus's source, and it also
refused every call to a `vstd` function with a `requires` anywhere in a
verified crate (`vec[i]`, `?`, `unwrap`, `vec!`, and by reading every
`for` loop), and panicked on `String ==`. Verus proves a callee's
precondition at each call, so those refusals guarded nothing, and the
audit found they caused most of the correct Rust rewritten for the tool
(the core's 342 `while` loops among it). Code already shaped by the flag
stays as it is until a change touches it.

### D76. CI gates only pushes to origin/master; `just quick` gates every commit (superseded by D93 on 2026-12-17)

The owner chose it on 2026-12-12; it supersedes D72. Every commit runs
`just fmt` and then `just quick` (for documentation alone, the Markdown,
skills and REUSE checks). A commit waits for no CI run. A full CI run,
by pushing to a scratch branch `ci/<task>`, is the agent's call during
the work: when it added tests that Verus and `just quick` do not run, or
simply wants to see a full pass. One run is required: a finished feature
is checked once: its tip, rebased onto the current origin/master, goes
to `ci/<task>`, and only when every run passed is it squash-merged, as
one commit with the tested tree (a Verus feature as two, its frozen spec
and its proof, D71), and pushed to origin/master. Code reaches
origin/master fully checked, and the incremental commits before it wait
for nothing. After pushing to origin/master an agent does not wait for
the run the push starts; a failure there is fixed forward like any other
([testing-and-automation.md, CI as the gate](testing-and-automation.md#ci-as-the-gate)).

Reason: under D72 every commit waited for CI, 30 minutes to over an hour
a run, before the next could land, and in the M6 rounds of 2026-12-07
that waiting, the reruns after every rebase, and one GitHub Actions
outage took more of the day than the work. `just quick` already checks
formatting, clippy on both workspaces and every proof, so the full run's
remaining value (tests, the GUI tiers, other platforms) matters once a
feature is done, where the gate keeps it.

### D77. Each specification states its rules twice and is mutated before it counts (accepted; the prover's mutant runs superseded by D84 on 2026-12-12)

The owner chose it on 2026-12-12, on the
[2026-12-06 audit](audits/2026-12-06-verus.md)'s finding that Verus
accepted 12 of 30 misreadings applied to an exec body and its spec
function together, and that the specifications' second check (the
property tests and review by a person) was mostly missing. It refines
D71's two roles. The `verus-specifier` writes exec bodies as stubs only,
writes the properties from the design rather than from code, states
every property's rule a second time in another form than the spec
function its contract names (literal cases, a lemma in values, worked
examples or a relational property), makes each contract determine its
result, and plans for each property a slip and a misreading it should
catch. The `verus-prover`, once the gate passes, runs those mutants on a
copy of the tree; one Verus accepts goes back to the specifier. Each
component's test that checks the spec apart from its author is named, or
has a `TODO.md` item, and is written by neither role. For the
high-stakes components listed in
[implementation/verus.md](implementation/verus.md#specifications-that-catch-a-wrong-rule)
the owner reads the top-level statements. The ledger gains the fields
*Exec bugs a failed proof exposed*, *Second statements*, *Mutants* and
*Second check*.

Reason: a rule written once, in a spec function every other statement
names, verifies however it is read, and a spec checked only by the agent
that wrote it, against code written in the same session, has no
independent check at all. Restating the rule, mutating it and testing it
from the design are cheap next to the proofs, and they are what makes
"verified" say that the spec is the intended one. Existing components
are not rewritten for this rule; a change that touches one brings the
properties it changes up to it.

### D78. The owner's answers of 2026-12-12 to Q114, Q115, Q119, Q135, Q136 and Q160 (accepted; Q114's span read by D115 on 2026-12-19)

The owner answered on 2026-12-12 (open-questions.md has each answer): an
opaque ID's span in a log value ends at the first space or control byte
(Q114); the logging layer drops the SDK's device ID and key fields
(Q115); EG-16 to EG-20 refuse an `http` hop from a `.onion` host to
another host's `http` and a hop from `host` to `host.` on an isolated
slot (Q119); a deliberate mark-read sends no permit (Q135, no change);
two room-scope settings decide whether `notifications.content = full`
shows an encrypted room's decrypted text (default shown) and whether a
notification names its room (default not) (Q136); and a room-scope
setting decides whether media on another server than the account's own
loads without a click (default it loads) (Q160).

Reason: the owner's choices. Q114, Q119, Q136 and Q160 change verified
components (LR-4's span, EG-16 to EG-20, NT-2's `spec_shows_body` and
the posted text, EG-24's `media_loads`), so each goes through the
verus-specifier and the verus-prover (D71, D77) before the shell reads
the new settings.

### D79. The owner's answers of 2026-12-12 to Q145 and Q195: hint rows, and a workspace that holds its profile (accepted)

The owner answered on 2026-12-12. Hint labels follow rows: targets whose
vertical extents overlap form a row, rows go top to bottom, and targets
left to right within a row (Q145, a change of KT-5). A window's
workspace holds its profile, and a panel never moves between windows:
the core has no edit that carries a panel to another window, and every
edit that adds a panel (`open`, `insert`, `split`, `replace_context`,
`open_thread_tab`, the layout loaders) is checked against the
workspace's own profile, refusing a panel of an account not at home
(Q195, a change of LT-44 to LT-46 and of `transfer`). This supersedes
D37's bullet on edits that carry panels between windows; the rest of D37
stands.

Reason: the owner's choices. Holding the profile in the workspace takes
one argument the shell could get wrong out of every edit, and with no
move between windows a panel's account can only enter a window through
an edit that checks it.

### D80. The owner's answers of 2026-12-12 to Q138, Q140, Q141, Q161, Q162, Q179, Q186 and Q187 (accepted)

The owner answered on 2026-12-12 (open-questions.md has each answer):

- **Pooled rows.** Unpinning a pooled row and reporting its sender ask
  first, as built, and whether acting on a pooled row asks at all is a
  room-scope setting, `key_pool.confirm` (`ask` by default, or `allow`),
  covering every action D46 and D56 name (Q138). This supersedes D46's
  and D56's rule that such an action always asks.
- **Polls.** A poll's end sends what Element X sends, once its source is
  read (Q140). A failed back-fill is asked for again as PL-20 to PL-24
  specify, and also when the account's sync comes back after it was
  offline (Q179).
- **Attachments.** A failed re-parse is never sent (Q141, as built). A
  type kyubi has no parser for is a parsed item with an `Unknown`
  finding the user may confirm (Q186). A video always needs a
  confirmation (Q161). The re-encode runs the keep list over its own
  output, and benign headers such as JFIF's are not findings (Q187).
- **Saved files.** `saved_name` takes seven more shell-interpreted
  extensions and cleans the rest of the name: separators, control and
  bidirectional characters, reserved device names and length (Q162).

Reason: the owner's choices. A confirmation is a default the user may
turn off, as kyubi's other privacy prompts are settings; the poll text
follows D23; the attachment answers keep a file kyubi cannot read whole
from going out unseen while letting the user send it knowingly. KS-24,
AT-5, AT-9, AT-10, AT-19 and PL-20 to PL-24 change, so each goes through
the verus-specifier and the verus-prover (D71, D77) before the shell
reads the new setting.

### D81. The owner's answers of 2026-12-12 to Q146, Q157 and Q165 (accepted)

The owner answered on 2026-12-12 (open-questions.md has each answer):

- **A space's child.** Adding a room to a space sends only
  `m.space.child` unless the user ticks an option in the add dialog that
  also makes the space the room's canonical parent (`m.space.parent`
  with `canonical: true`). The option shows only where the account may
  send that event in the child room, and the core's permit names both
  events and both rooms (Q146). Whether a removal offers to clear the
  parent is still open; until then it sends only `m.space.child`.
- **Timeline selection.** A focused timeline selects no row by itself,
  and a selection on the newest row does not follow new messages (Q157,
  TL-10 unchanged).
- **UI Automation.** Timeline rows stay articles in a feed; automation
  selects with `j` and `k` through the endpoint (Q165, no change).

Reason: the owner's choices. A second state event in another room is
something the user should choose to send and see named, not a side
effect of the SDK's call. The selection stays where the user put it.

### D82. The owner's answers of 2026-12-12 to Q158 and Q170: timeline keys and paging (accepted)

The owner answered on 2026-12-12 (open-questions.md has each answer).
From no selection, `j` selects the oldest row on screen and `k` the
newest row on screen (Q158, a change of TL-6). The panel steps the
paging watch again after a page's answer that loaded rows, so loading
does not stop when the rows arrive before the answer (Q170, a change of
verification.md §36's reading 10).

Reason: the owner's choices. `j` moves down and `k` up from what the
user sees, without the jump to the oldest loaded row that made the
navigator's rule wrong for a timeline; and a page's two messages may
arrive in either order.

### D83. `just quick` runs only the checks a change can affect, `just fast` builds nothing, and CI caches Windows targets (accepted; where and when its stages run superseded by D93 on 2026-12-17)

The owner chose it on 2026-12-12; it amends D76, whose rule that every
commit runs `just quick` stands with `just quick` made change-aware. The
owner's intent: `just quick` should be almost instant, so that agents
iterate as with a language server. `just fast` runs what builds nothing:
Markdown, the skill mirror, REUSE, the format check of the Rust files
changed since the merge base with `origin/master`, and the Verus API
scan (D75); agents run it while iterating. `just quick` runs `just fast`
and then only the cargo stages that the branch's changes since that
merge base can affect, counting committed, staged, unstaged and
untracked files: clippy on the root workspace or on `tor/` when its
crates or build configuration changed, `cargo verus verify` on each
verified crate whose sources or path dependencies changed (a
`kyubi-core` change gates `kyubi-core`, `kyubi-settings` and
`kyubi-media`), and the erasure build of `kyubi-core` or `kyubi-socks`
when it changed. A change to the justfile, the toolchain pin, `.cargo/`
or the scripts that choose and build the stages runs every stage, and so
does a path nobody classified or a missing merge base; documentation, CI
and the other scripts run no cargo. `just quick-all` runs every stage.
`origin/master` is the base because CI passed every tree on it (D76).
`scripts/quick-plan.py` chooses and prints each stage with its reason;
`just quick-plan-test` checks its rules, and the rules are listed in
[development.md](development.md#just-recipes). `CARGO_BUILD_WARNINGS`,
each worktree's own `target/quick`, its seeding and `--workspace` stay
as they were.

The format check of `just fast` is narrowed the same way, a step beyond
the request: over every file it took 111 to 196 s of each run below,
almost all of it verusfmt over `kyubi-core`'s 120 files (2 to 4 s a
file). It runs `cargo fmt --check` on each changed crate formatted as
Rust and verusfmt on each changed file of `kyubi-core` or `kyubi-socks`,
which is what `cargo verus fmt --check` runs, narrowed (cargo-verus's
`plan_formatting`, read at Verus `1ce6a59`); a change to a formatter
setting, the toolchain, a workspace manifest or the justfile, or no
merge base, runs the whole `just fmt-check`. CI's `fmt` job and
`just check` still run the whole check.

*Measured 2026-12-12* on a Windows development machine shared with other
agents' builds, so each figure varies by tens of percent between runs:
every stage of the old `just quick` apiece, in a new worktree's own
`target/quick` at master `b21dc7e`.

| Round | Whole | Markdown, skills, REUSE, format, API scan | Cargo stages |
|---|---|---|---|
| first run, seeded (seed 123 s) | 16 min 56 s | 233 s, of which the format check 196 s | 660 s: clippy 129 s and 15 s, Verus 311, 65, 57 and 37 s, erasure 40 and 6 s |
| again, nothing changed | 3 min 53 s | 148 s (format 111 s, REUSE 28 s) | 85 s |
| after touching a `kyubi-ui` file | 4 min 28 s | 184 s (format 135 s, REUSE 37 s) | 84 s, root clippy 21 s of it |
| after touching a `kyubi-core` file | 7 min 51 s | 141 s (format 129 s) | 330 s: Verus on `kyubi-core` 228 s, root clippy 46 s |

Of the format check, `cargo verus fmt --check` on the root workspace
took 126 s and plain `cargo fmt --check --all` 11 s. REUSE took 9 to 37
s whole, and `reuse lint-file` on three files no less, since most of it
is starting the tool and reading the project.

The new recipes, the same day and machine, in the same warm
`target/quick`, each against the commit that brought them
(`KYUBI_QUICK_BASE=HEAD`), with a comment line added to one file and
removed again:

| Change | `just fast` | `just quick` | Stages run |
|---|---|---|---|
| none | 20 s | 15 s | none |
| a `kyubi-ui` file | 16 s | 47 s | root clippy |
| a `kyubi-core` file | 15 s | 6 min 19 s | root clippy, Verus on `kyubi-core` (3,595 verified), `kyubi-settings` and `kyubi-media`, `kyubi-core`'s erasure |
| a `kyubi-socks` file | 15 s | 1 min 21 s | tor clippy, Verus on `kyubi-socks` (124 verified), its erasure |

REUSE is most of what is left of `just fast` (9 to 37 s); Markdown takes
2 to 6 s, the skill mirror and the API scan a second or two each. A
change to `kyubi-core` stays slow because Verus proves the whole crate
again. Each gate was seen to fail the same day: a misformatted line in a
`kyubi-ui` file and in a `kyubi-core` file failed `just fast` (through
`cargo fmt` and through verusfmt), an unused variable in a `kyubi-ui`
file failed `just quick` in root clippy, and a false `ensures` in
`kyubi-socks` failed it in Verus.

`just fmt`, which comes before `just quick`, still formats every file:
218 s on a tree with nothing to format, the same day and machine. It is
now most of what a commit outside `kyubi-core` waits for, and narrowing
it like the check is an open item in
[TODO.md](../TODO.md#testing-and-automation).

`just quick` runs no `cargo doc`, so a rustdoc lint (denied through
`CARGO_BUILD_WARNINGS` in CI's lint job) is first seen in CI; one was,
on 2026-12-12. Measured the same day in the same `target/quick`, with
clippy's flags (`--workspace --no-deps --all-features`): on the root
workspace the first run took 7 min 2 s, a run with nothing changed 20 s,
after touching a `kyubi-ui` file 28 s and after touching a `kyubi-core`
file 1 min 46 s; on `tor/` the first run took 2 min 30 s and a run after
touching a `kyubi-socks` file 51 s; the HTML takes 117 MB. It is left
out of `just quick`: it would add more than half again to the common
`kyubi-ui` commit for a lint that fires rarely, and CI's lint job
catches it before the feature reaches `origin/master`, at the cost of
one more CI run at landing.

Reason: the owner's intent, and the numbers. Most of a warm run went to
checks a change could not affect: the format check of unchanged files
and the cargo stages of crates nobody touched. A stage that has nothing
to rebuild still costs seconds to a minute here, and the format check
over every file costs two to three minutes on every run. CI checks every
stage of the finished feature before it reaches `origin/master` (D76),
so a stage skipped locally is checked before it matters.

CI's Windows lint, test and gui-windows jobs cached only the cargo
registry from 2026-12-02, when a Windows target save ran 45 minutes and
failed a job, and took 10 min 27 s to 13 min 35 s (lint), 13 min 25 s to
17 min 8 s (test) and 15 min 2 s to 21 min 8 s (gui-windows) in the four
green runs of 2026-12-12 before this, against 1 min 33 s to 1 min 59 s
for Linux's cached lint job. They now cache their target directories
too: rust-cache keeps only the dependencies' units, not the workspace
members' or the test binaries. The Windows test and gui-windows jobs
build with `CARGO_PROFILE_DEV_DEBUG=line-tables-only`, which changes
nothing for the root workspace (its dev profile gives its crates line
tables and its dependencies none, which the variable does not override)
and gives `tor/`, which has no dev profile, line tables in place of full
debug info. Cargo documents line tables as the least debug information
that still gives backtraces their file names and line numbers
([Cargo Book, Profiles, `debug`](https://doc.rust-lang.org/cargo/reference/profiles.html#debug),
read 2026-12-12); no backtrace from these jobs was captured to check it.

*Measured 2026-12-12* on the scratch branch `ci/check-speed`, with
Windows caches saved there for the purpose (run 49002878931, a commit
removed before landing). The first attempt saved the caches, the rerun
restored them as exact matches and saved nothing:

| Windows job | Before (four green runs) | Saving the cache | From the cache |
|---|---|---|---|
| lint | 10 min 27 s to 13 min 35 s | 10 min 23 s; save 71 s; target 2.6 GB on disk, cache 0.93 GiB | 4 min 10 s; restore 75 s |
| test | 13 min 25 s to 17 min 8 s | 20 min 9 s; save 97 s; target 8.3 GB, cache 1.37 GiB | 7 min 30 s; restore 80 s |
| gui-windows | 15 min 2 s to 21 min 8 s | 18 min 1 s; save 117 s; target 4.8 GB, cache 1.24 GiB | 10 min 14 s; restore 55 s |

The tip that lands, without the temporary save, passed every job on
`ci/check-speed` (run 49008056389) with no Windows target cached: lint
13 min 39 s, test 16 min 49 s, gui-windows 19 min 2 s. A run's slowest
job went from gui-windows at 15 to 21 minutes to gui-windows at about 10
and the Windows verify job at 6 to 9, which caches nothing. The three
Windows caches take 3.5 GiB of the 10 GB GitHub gives the repository,
where the registry-only ones took 0.8 GiB. The repository was already at
the limit (10.1 GiB in 15 caches before the measurement), and GitHub
evicts the least recently used past it: during the measurement it
evicted the nightly macOS caches, the a11y-linux one and
release-check's. Once master's caches are saved, master's own come to
about 9.2 GiB, so the caches of the workflows that run less often will
keep being evicted, and those runs build cold
([Q278](open-questions.md#for-the-user)).

### D84. An independent mutation pass replaces the prover's mutant runs (accepted)

The owner chose it on 2026-12-12. Under D77 the `verus-prover` ran the
specifier's planned mutants on every component once its gate passed. The
first full round (2026-12-12: CT-13, CT-14, MB-8 and LT-47) ran 37
planned mutants, about three hours of machine time, and Verus rejected
every one; the mutants that found gaps were the 2026-12-06 audit's,
written by an agent that had not written the specification, of which
Verus accepted 12 of 30. Planning a mutant is where D77 earned its keep
in that round: the specifier added clauses where a planned mutant would
have passed.

- **Kept from D77.** The specifier still states each rule twice, makes
  each contract determine its result, and plans for each property a slip
  and a misreading in the ledger's *Mutants* field.
- **Dropped.** The prover does not run the planned mutants. Its ledger
  entry's *Mutants* field says they were not run by the prover under
  D84.
- **Added.** Every few specification batches, and before a milestone's
  exit, an independent mutation pass runs over the components specified
  or changed since the last pass. Its agent is neither the component's
  specifier nor its prover, reads only the design documents and the
  frozen specification (never the proofs), writes its own misreadings of
  the design and slips of the bodies, adds the specifier's planned ones,
  and runs them as `docs/implementation/verus.md` describes (a
  misreading against the whole gate, slips in focused runs). Each
  survivor goes to the specifier; the pass gets a ledger entry of its
  own.

This supersedes D77's sentence that the prover runs the mutants once the
gate passes; the rest of D77 stands.

Reason: mutants chosen by the author of the specification or the proof
test what that author already believes the specification says, and found
nothing at a high cost; mutants chosen by someone reading the design
apart from the specification are the ones that found gaps.

### D85. The owner's answers of 2026-12-13 to Q260 (accepted)

The owner answered on 2026-12-13 (open-questions.md has the answer):

- **The size of a re-encoded image (Q260 (1), (2)).** AT-20 and AT-21
  stand as specified: the long edge is the bound, the short edge the
  nearest whole pixel, a half upwards and at least 1, and a bound that
  cannot be read, or of 0, refuses the image.
- **Its format (Q260 (3), (4)).** An image is written as JPEG when no
  pixel is transparent, and as lossless WebP when one is, in place of
  PNG for an image with an alpha channel. `image` 0.25.10 writes WebP
  only losslessly (VP8L), so no dependency changes. This supersedes step
  6 of the image pipeline in privacy-and-security.md as it stood, and
  AT-22 and AT-23 change through the verus-specifier and the
  verus-prover (D71, D77) before the shell's re-encode reads them.
- **The numbers (Q260 (5)).** `privacy.attachments.jpeg_quality`, a new
  setting, application scope, `replace`, default 85, bounds 1 to 100;
  `privacy.attachments.max_dimension` keeps its default of 2048, bounds
  1 to 16384. Reason: the owner's choices. An opaque image stored with
  an alpha channel is sent as the smaller JPEG; a transparent one keeps
  its transparency at a smaller size than PNG gives, with no new
  dependency; the numbers are settings because the trade between size
  and quality is the user's.

### D86. gpui-pre-windows is built without debug assertions in every profile that has them (superseded by D137 on 2026-12-21)

Proposed on 2026-12-14 (M6 task 17D); the owner has not reviewed it. The
root `Cargo.toml` sets `debug-assertions = false` for the package
`gpui-pre-windows` alone under `[profile.dev.package]` and
`[profile.automation-opt.package.gpui-pre-windows]`; every other crate
keeps its profile's setting, and the automation compile guard, which
reads `debug_assertions` in kyubi's own crates, is unchanged.

gpui-pre-windows 0.3.14 compiles its HLSL shaders with `fxc.exe` in its
build script and embeds them only when the build script and the library
are compiled without `debug_assertions` (`build.rs`, `compile_shaders`;
`src/directx_renderer.rs`, `RawShaderBytes::new` and the `include!` of
`shaders_bytes.rs`). With them, the library compiles
`env!("CARGO_MANIFEST_DIR")/src/shaders.hlsl` at run time with
`D3DCompileFromFile`, so a binary run on a machine without the build
machine's cargo registry at the same path fails with "Creating DirectX
renderer". That is every CI-built Windows automation binary
`just ctl-fetch` installs (found by M6 task 17B on 2026-12-14). A
named-package override applies to every unit of the package, its build
script included (Cargo 1.100, `src/workspace/profiles.rs`,
`merge_toml_overrides`; the Cargo book's profile precedence ranks a
named package above `build-override`), so no `build-override`, which
would rebuild every build script and proc macro, is needed.

It holds for `dev` as a whole, not only for automation builds: the
automation build is a `dev` build sharing every dependency with
`cargo build --workspace`, so a setting scoped to it would build the
graph twice. A dev binary copied between machines gains the same fix.
The costs: every Windows build of the root workspace, `cargo clippy`
included, runs `fxc.exe` from the Windows SDK (the build script finds it
through `GPUI_FXC_PATH`, `PATH` or the SDK's registry key; the hosted
`windows-2025` runner has it, as the release-check job's release builds
show); gpui-pre-windows in a dev build no longer asks for the DXGI debug
layer or reports live D3D objects, its shaders are optimised instead of
compiled with debug information, and editing `shaders.hlsl` in the
registry no longer takes effect at the next launch. A panic in its
window procedure still ends the process: with debug assertions it is
caught and aborts, without them it unwinds into an `extern "system"`
function, which aborts too.

Reason: the narrowest setting that makes a CI-built Windows binary
self-contained; the alternative, a CI cargo home at a path every fetch
recreates, would tie each fetching machine to the runner's layout.

### D87. The composer sends through key bindings over gpui-base's input (proposed)

Proposed on 2026-12-14 (M6 task 18D) on Q44's test; the owner has not
reviewed it. The composer's `enter`, `secondary-enter` and `escape` are
key bindings under `Composer > Input`, bound after gpui-component's
bindings so they win at equal depth, and their actions decide what the
press does by asking the core (`enter_step`, `escape_step`). The
composer leaves gpui-base's `submit_on_enter` unset and ignores
`InputEvent::PressEnter`. This keeps the route the design proposed
([The composer](ui-and-keyboard.md#the-composer)) and drops the event
route it held in reserve for an IME that the binding would break.

Q44's tests showed that the predicates parse and that the bindings win
over gpui-base's `Input` bindings of the same keys; they also showed
that GPUI runs a binding whether or not text is marked, and that kyubi's
`escape` takes gpui-base's commit of an open composition. What keeps a
composition safe is the platform giving a composing IME the key first:
macOS and X11 with XIM do by gpui-pre 0.3.14's source; Windows does by
Win32's input model (`VK_PROCESSKEY`), outside GPUI's source and not
checked; GPUI's Wayland client was not read. No test has checked any of
them with a real IME
([Q44](open-questions.md#settled-by-a-test-or-prototype)).

Reason: a binding is a named action the palette lists, the user can
rebind and `kyubi-ctl do` dispatches (D25), and one handler can choose
between sending and accepting a completion, which the event route
cannot; the event route would not protect a composition either, since
gpui-base emits `PressEnter` from the same `enter` binding.

### D88. One comparison of a name with a literal may stay in the shell (proposed)

Proposed on 2026-12-15 (M6 task 26S); the owner has not reviewed it. It
would add one case to D15: a choice that is a single comparison of a
name with a literal the design or the code writes out needs no function
in `kyubi-core`. A test pins the literal, and the component's section in
[verification.md](verification.md#exception-classes) records the reason
and what is not proved. Once the code chooses by more than the literal,
or chooses what is done with a value, the choice is the core's.

It covers two cases today: the field names the logging layer drops or
learns a host from, and the first word by which a status text put as a
bare string is a refusal ([Q331](open-questions.md#for-the-user)). (A
third, which power event is a resume, was added under D111 on
2026-12-19; the list in verification.md is the current one.)

Reason: a contract over such a comparison could only repeat the literal,
so it would prove nothing a wrong literal would fail. Without this
record the two cases fall in none of D15's exception classes, and each
needs a core function.

### D89. Opus writes specifications, and an auditor checks each before its proof (accepted)

The owner chose it on 2026-12-16, on the
[audit of that day](audits/2026-12-16-spec-audits.md). It supersedes the
models and efforts D71 names; D71's split of the roles and the frozen
spec stand, and so do D77 and D84.

- **Models.** The `verus-specifier` and the `verus-prover` run on Opus
  5.5 at `high`, and so does D84's independent mutation pass. The
  specifier, the prover, the auditor and the mutation pass's agent of
  one component are separate agents.
- **The audit.** Every frozen spec is audited before its proof starts,
  by the `verus-auditor` (Fable 5.2 at `high`), which reads the design
  before the spec and reports each case where the spec permits what the
  design rules out, and every doubt it dropped. The findings go to the
  specifier; the ledger's *Spec review* names the auditor's model, its
  findings and what became of each.
- **Without Fable.** When Fable cannot be used, a fresh Opus agent
  audits in its place, and the ledger says so. A high-stakes component
  ([list](implementation/verus.md#specifications-that-catch-a-wrong-rule))
  then gets Fable's audit later, under a `TODO.md` item.
- **No advisor.** No role relies on the harness's advisor tool.

Reason: a wrong spec is proved as easily as a right one, and having the
stronger model write it did not prevent that. In the audit Opus found 15
of 18 known flaws and part of one more, and wrote a spec in which
neither auditor found a wrong rule; Fable found one more issue than Opus
each time both audited the same spec. One audit cost a small part of
what one specification task on Fable had cost. A clean audit does not
show a spec right: both models missed one flaw, and a rule the design
never states can only be asked of the owner.

### D90. Risky changes to unverified code are reviewed once before they land (accepted; its model superseded by D195 on 2026-12-22)

The owner chose it on 2026-12-16. A change to code outside `verus!` that
touches one of these is reviewed once by the `shell-reviewer` subagent
(Fable 5.2 at `high`), which did not write it, before it lands on
`origin/master`:

- networking: building clients, proxies, routes and DNS;
- Tor: the bridge, its helper and its gates;
- encryption keys, sessions and other secrets;
- the separation of accounts, their timing included;
- what leaves the machine.

It is for changes of behaviour: documentation, formatting, and tests
that change no shipped code need none. The unit is the finished feature,
not each commit. The author answers each finding: a fix, a reason why it
does not hold, a `TODO.md` item, or a Q-number. A confirmed bug is fixed
before the change lands. The landing commit's message names the
reviewer's model and what became of the findings. Fixes are not sent
back for another review. When Fable cannot be used, the owner is asked
before another model reviews.

This does not replace D16's third-party egress review, which decides
whether a new host or new content may leave at all, and the review of a
spec stays with D89.

Reason: the proofs and D89's audits stop at the verified core. One of
the most serious mistakes found in review so far was in unverified code:
a Tor gate that opened again after a port change for clients built for
the old port. One targeted review of such a change replaces advice asked
for on every task, most of which changed nothing in the code.

### D91. The design language is Suzuri (accepted)

The owner chose it on 2026-12-16
([Q117](open-questions.md#for-the-user)): the general look, the
navigator with accounts on top and spaces on the left, the timeline, and
the members inside each room's panel, with looks and navigation before
features in the first pass. What is built is
[design-language.md, The language kyubi uses](design-language.md#the-language-kyubi-uses).

- **Colour and type.** `kyubi-light` and `kyubi-dark` take the
  proposal's values, with its two extra tokens `on_accent` and
  `user_colors`. Source Sans 3 and JetBrains Mono ship inside the binary
  (OFL-1.1), which answers [Q116](open-questions.md#for-the-user).
  (Monospace face amended to Source Code Pro by D97.)
- **The navigator**, refining D38, whose rules on accounts and contexts
  stand: the account rail is a row along the top, each account its
  avatar; the space tabs are a column down the left, each space its
  avatar; the tree of the chosen space's rooms and subspaces is beside
  it. An account is told apart by its avatar and its marker colour
  together there, and its name is in the tree's heading, in every
  tooltip and accessible label, and in every timeline's header and
  composer. (Marks, titlebar casing, the space rail's `+` button and the
  living spec location are updated by D98.)
- **A room's members** open in a sidebar of its own timeline panel. The
  members view stays for a list in a panel of its own.
- **A tab bar is drawn only for a group of more than one panel.**

The parts of the proposal that show the plans in
[docs/plans/](plans/README.md) are not decided by this record, and the
other proposals stay in the repository as what was considered.

### D92. Matrix IDs are shown where names could be mistaken (accepted; the composer's user-ID chip and a direct message's address superseded by D104 on 2026-12-18)

The owner asked for it on 2026-12-17: accounts, people and rooms may
share display names, so where that would mislead, the window draws the
identifier itself.

- A composer says `Send encrypted as @user:server to #room:server`, with
  the room's main alias or else its room ID; once a draft hides it, the
  account's user ID stands before the draft. A member's user ID stands
  under their name. Tooltips give a room's address, the account's user
  ID and whom a mention names.
- This replaces D91's "in every timeline's header and composer" for the
  account's name: the header shows the room's own avatar, name and
  topic, with the account as its colour down the edge and in the tooltip
  and the label.
- **The identifiers are drawn and nowhere else.** An account actor hands
  them to the window as text (`RoomEntry::address`, `Member::user_id`,
  `Profile::user_id`), and no command takes them back: rooms and people
  are still named by interned keys. They are in no accessible label,
  description or placeholder, no `accessibility_id`, no semantic
  snapshot, no `Debug` output and no log. A screenshot shows them, so a
  shared one needs the same care as one that shows messages.

Reason: the owner's choice. One language lets the placeholder colours go
and the views be drawn once.

### D93. Work compiles on CI, features land one at a time, and the landed app is installed (accepted; local master update amended by D103 on 2026-12-18; who frees the lock amended by D142 on 2026-12-21; one feature at a time amended by D220 and D229 for 2026-12-22 to 2027-01-03)

The owner chose it on 2026-12-17. It supersedes D76, and D83 where that
said when and where the stages of `just quick` run; D83's choice of
stages stands and CI uses it.

- **Work compiles on CI.** Agents compile, test and verify nothing on
  the developer's machine unless its user asks for that. The local gate
  before a commit is `just fmt` and `just fast`, which build nothing.
  Every recipe still works locally for whoever prefers it.
- **Work in progress gets feedback, not a gate.** A push to a working
  branch runs `quick.yml`: clippy on the workspaces changed, and Verus
  and the erasure build on the verified crates changed, on Linux alone.
  Nobody waits for it. Windows, the tests, rustdoc and the end-to-end
  tiers run before the landing. `on-ci.yml` runs any other command on
  Linux or Windows on request.
- **Every commit on master passed as it is.** `just land` squashes the
  feature onto the latest `origin/master` first and has CI check that
  very commit, which then becomes master; under D76 the commit that
  landed was made after the check and had no run of its own. The branch
  `ci/landing` is a lock, so features land one after another and master
  does not move under a run. A Verus feature's frozen spec (D71) is the
  one commit checked only with its successor: its proofs are open by
  design.
- **Documentation alone compiles nothing**, on any branch.
- **The landed app is installed.** `app.yml` builds `kyubi` and
  `kyubi-tor` under the release profile after each landing, and
  `just app-install` puts them where the user's other applications are,
  with a menu entry, keeping the version before. On Windows a release
  build is a windowed program, so it opens no console and shows a
  refusal to start in a dialog.
- **What runs after a landing is read at the next one.** The nightly
  macOS and fuzz runs, CodeQL and the security alerts gate nothing, so
  `just land` ends by listing what they have found (`just attention`).
  The agent that landed fixes what its own change caused and reports the
  rest.
- **A fork works on its own.** Every script takes the repository from
  `origin` (`just gh`), so a fork's agents use the fork's CI, its master
  and its builds, and offer work upstream by pull request.

Reason: local builds filled the disk and took longer than CI in a new
worktree, which every thread now has (17 minutes for a first
`just quick`, D83). What remained of the per-commit gate's value is
early notice of broken code, which needs neither two systems nor anyone
waiting. Master is kept passing because every thread starts from it, the
installed app is built from it, and a regression can only be bisected
through commits that build. Pull requests would add a step and no check,
with one developer.

### D94. The left dock is the navigator's sidebar (accepted)

The owner asked for it on 2026-12-17: the navigator's sidebar is
special, not a panel to split or duplicate. It narrows D17, where any
view goes anywhere and no view is required, for this one view, and sets
aside a second navigator as a layout of its own
([navigator-and-splits.md](plans/navigator-and-splits.md)).

- While the left dock holds the navigator alone, as every built-in
  layout starts, it stays so. The sidebar is not split, split out,
  zoomed, collapsed or moved; no other panel moves into the left dock;
  and no target link names the sidebar's group.
- Closing the navigator hides the dock, so there is always one
  navigator, and opening it shows the same one.
- Showing, hiding, auto-hiding, resizing and focusing the dock stay as
  they are for every dock.
- The core answers whether an edit may run, for the layout as it is; the
  layout's own rules and proofs do not change. A left dock that is
  anything else, as a layout from elsewhere could have, is an ordinary
  dock.

Reason: the owner's choice. The navigator shows what the window is
signed in to and how to add an account, so a window without it, or with
two, was a state a key press could reach and nobody wanted.

### D95. The checks are named for what they do: `lint`, `check`, `ci` (accepted)

The owner chose it on 2026-12-17. It renames recipes and changes nothing
they run, except that `just check all` replaces `just quick-all`.

| Before | Now | What it is |
|---|---|---|
| `just fast` | `just lint` | Everything that builds nothing; with `just fmt`, the local gate (D93) |
| `just quick` | `just check` | `just lint`, then clippy and Verus on what the branch changed |
| `just quick-all` | `just check all` | The same on everything |
| `just check` | `just ci` | CI's jobs but the end-to-end tiers, to reproduce a CI failure |
| `just lint` | `just clippy` | Clippy, rustdoc and the lint canary |

What was named after them follows: `check.yml` and `check-verus.yml`
(`quick.yml`, `quick-verus.yml`), `scripts/check-*` (`quick-*`),
`target/check` (`target/quick`), the `KYUBI_CHECK_*` variables
(`KYUBI_QUICK_*`), and the `clippy` job of `ci.yml` and `ci-macos.yml`
(`lint`).

Two names changed meaning, `just check` and `just lint`. Records before
this one, the verification ledger, research, audits, answered questions
and TODO.md's Done items keep the names of their day; read them with the
table.

Reason: `quick` and `fast` each named a speed, relative to a recipe that
was slower at the time, and said nothing about what ran. `just check`
now means about what `cargo check` leads one to expect.

### D96. An account is called by its user ID (accepted)

The owner asked for it on 2026-12-17: an account has a name already, its
user ID, and one field takes it at login. It goes further than
[D92](#decision-records), which drew the user ID only where a name could
be mistaken.

- **The window draws the user ID** wherever it named an account by the
  registry's label: the navigator, tabs, headers, dialogs, the status
  line and the title of a desktop notification. A notification that
  several accounts share has their labels, so that no record handed to
  the OS says which user IDs are one person's. Beside the account's own
  avatar its display name may stand instead, as before. A short tag
  (`accounts.marker_tag`) still replaces the name where one is set.
- **"Account N" is what the accessibility tree and the snapshot say**,
  and what is drawn while the user ID is not known, as for an account
  that is paused or locked. D92's rule stands: the ID is in no
  accessible label, snapshot, `Debug` output or log, so something
  neutral has to name the account there. The registry's `label` holds
  nothing else, and there is no nickname to set.
- **The login checks it.** The form for a new account asks for the whole
  user ID. The homeserver is found from it, and an address is typed only
  where the server's name does not lead to it. If the server signs in
  another user than the one typed, kyubi logs that session out again,
  creates nothing on that user's account and adds none here.

Reason: "Account N" was an early default (2026-12-01), proposed so that
the user ID would not reach the registry unless the user typed it. The
registry is sealed in any case (D32), the rename that would have made
the label useful was never built, and a number says nothing about which
account it is.

### D97. Source Code Pro replaces JetBrains Mono (accepted)

The owner chose it on 2026-12-17, amending D91's monospace typeface
([Q116](open-questions.md#for-the-user)). Kyubi bundles Adobe's
**Source Code Pro** (`Regular` and `Semibold`, release
`2.042R-u/1.062R-i/1.026R-vf`, OFL-1.1 with Reserved Font Name "Source")
beside **Source Sans 3** in `crates/kyubi-ui/assets/fonts/`, replacing
JetBrains Mono.

Reason: Source Code Pro was designed as Source Sans's monospaced
companion and matches its vertical proportions exactly (`x-height`
`0.486`, `cap-height` `0.660`, measured from both bundled TTFs), whereas
JetBrains Mono (`0.550` / `0.730`) reads optically oversized when Matrix
IDs, room addresses and inline code sit inside Source Sans 3 prose. Its
upright cuts cover Latin Extended, Greek and Cyrillic, and both faces
share one OFL-1.1 holder and Reserved Font Name.

### D98. Living design specification and nine-tails brand marks (accepted; the monochrome mark superseded by D129)

The owner chose it on 2026-12-17, completing
[Q117](open-questions.md#for-the-user) and updating D91's marks and
window chrome:

- **Living specification in `docs/design/`.** Brand assets (`brand/`),
  canonical theme TOMLs (`themes/`), the token showcase (`index.html`),
  and offline interactive mockups (`mockups/`) live directly under
  [docs/design/](design/README.md) and are edited in place as the UI
  evolves, rather than opening new proposal directories unless doing a
  major redesign. The four earlier folders under
  [docs/design/proposals/](design/proposals/) remain frozen as history.
- **Brand marks.** The application icon (`kyubi-icon.png`), circular
  crest (`kyubi-crest.png`), logotypes (`kyubi-logotype-*.png`) and
  woodblock mascots (`kyubi-mascot-*.png`) derive from Kitsune & Iron's
  coiled nine-tails icon
  ([proposals/kitsune-iron/brand/kyubi-icon.png](design/proposals/kitsune-iron/brand/kyubi-icon.png)).
  A new single-colour nine-tails vector
  ([docs/design/brand/kyubi-icon-mono.svg](design/brand/kyubi-icon-mono.svg))
  replaces Foxfire's icon and Kitsune & Iron's earlier three-tail
  monochrome mark. All marks remain strictly local (D23).
- **Window titlebar.** Sets sentence-cased **Kyubi** beside the 18 px
  monochrome nine-tails mark (replacing lowercase `kyubi`).
- **Navigator and panel chrome.** The vertical space rail displays each
  space's avatar followed directly by a `+` button for creating or
  joining spaces and rooms (`navigator::OpenCreateJoin`, proposed
  binding `space n c`). Both the room list and the room panel header
  display each room's avatar (rounded squares for rooms and subspaces,
  circles for 1:1 direct messages; confirming D91 and D92).

Reason: settles the remaining brand and chrome choices out of proposal
status into one editable source of truth, replaces a monochrome mark
that read as three tails rather than nine, and gives space and room
creation a clear affordance right beside the spaces.

### D99. A preview ends by a deliberate act, not by focus (accepted; a click leaving focus in the navigator superseded by D200 on 2026-12-22)

The owner asked on 2026-12-17 for preview tabs that a double click
keeps, as in VS Code. Until then the core ended a preview when focus
entered it, so reading one room after another left a tab for each.

- A single click on a room, `p` and `enter` open it as the navigator's
  preview, which replaces the preview before it. A click and `p` leave
  focus in the navigator; `enter` focuses the preview.
- A preview becomes an ordinary tab when the user double-clicks the room
  or the tab, runs `navigator::OpenTab` or `panel::KeepOpen`, moves or
  drags the panel, types a draft in it, sends from it, or changes the
  navigator's target link. Focusing it, scrolling it and selecting a
  message in it do not keep it.
- A preview without focus sends nothing by itself (D11). With focus it
  is a panel like any other, so it sends what
  [Focus rules](ui-and-keyboard.md#focus-rules) allow a focused panel to
  send.

Reason: the navigator's plan proposed it
([navigator-and-splits.md](plans/navigator-and-splits.md)), and it is
the convention people know.

### D100. Dragging moves a panel; the core decides where a drop lands (accepted)

The owner asked on 2026-12-17 for drag and drop as the mockup has it
([workspace.html](design/mockups/workspace.html)).

- **What is dragged** is a room of the navigator, a row of its
  *On screen* list, a tab, or the header of a room that has no tab bar.
- **Where it lands.** Within 26 % of an edge of a tab group's panel, the
  nearest edge makes a new group there. Further in, it joins the group.
  On a tab bar it goes before or after the tab under the pointer, or
  last. A start panel has no edges: what is dropped takes its place.
- **A panel is moved, never copied.** A room that is open already comes
  from where it was, so a drag does what an open does not (D17). A panel
  dropped on its own group's middle stays and is kept (D99), and a
  group's only panel dropped on that group's own edge stays as it is.
- **What is dropped is kept, active and focused.** The navigator's
  sidebar is neither dragged nor dropped on (D94).
- **The core decides** both the zone, from integers, and what a drop
  does to the layout, and the shell runs the edit it names (D15). The
  same decision serves `panel::Drop`, the action a drop dispatches, and
  `tab_group::MovePanel`, its keyboard form (D25).

Reason: the owner's mockup. Which of two edges is nearest, and what a
drop on one's own group means, are the rules a shell gets wrong
silently.

### D101. The `kyubi` keymap preset is the default (accepted; digit chords, `secondary-p` and `secondary-t` amended by D104 on 2026-12-18; its chords superseded by D119 on 2026-12-20; its keeping of `vim-like` superseded by D560 on 2026-12-23)

The owner asked for it on 2026-12-17, adopting the default table of
[keybindings-and-actions.md](plans/keybindings-and-actions.md) and
superseding D28's choice of default. `keymap.preset` gains a third
value, `kyubi`, and defaults to it. `vim-like` and `standard` (D50)
stay, chosen by name.

- **Single chords do the frequent work, in text too:** the palette, the
  navigator, closing, splitting, tabs and the n-th group. Back and
  forward work outside text, where `alt` and an arrow do not move by
  word. Bare keys act on the selected room or message outside text, as
  in the vim-like preset.
- **`ctrl-h/j/k/l` move focus between groups outside text,** and with
  `shift` they move the panel. In text they keep what the input gives
  them.
- **`secondary-w` closes the panel everywhere,** in text too.
- **A quick reaction sends at once,** except on a pooled message, which
  asks first (D46).
- **A key is bound once its action exists.** The table's other keys wait
  in [TODO.md](../TODO.md) with the actions they name.

The rest of the plan is not adopted by this record: keymap files, `when`
predicates from a file, the split of `keymap.preset` into a base and a
modal layer, and other programs' keymaps.

Reason: the vim-like preset puts everything behind `ctrl-w` and `space`,
which nobody guesses, and neither works while a message is being
written, which is where the focus usually is.

### D102. A whole tab group is dragged by its tab bar (accepted)

The owner asked on 2026-12-17 to drag a group with all its tabs. The
mockup drags single panels only, so the rules are this record's, and
they follow D100's.

- **What is dragged.** The part of a tab bar that its tabs leave free
  drags the group. A part of it is always left, however many tabs there
  are. A tab still drags its panel alone, and a room alone in its group
  is dragged by its header, as a panel, which puts it in the same place.
- **Where it lands** is found as for a panel. Near an edge of another
  group, in any region, it becomes a group there, with its tabs in their
  order and the same one active. On the middle of another group, or on
  its tab bar, all its tabs join that group in their order, last or
  before the tab that was named. The active one stays active. A group
  that shows a start panel has no edges, and the tabs take the start
  panel's place.
- **On itself nothing happens,** wherever it is dropped.
- **It is moved and focused, and its previews are kept,** as a dragged
  panel's is. It is one edit, so one undo takes it back.
- **The core decides, and by key it is the same decision.**
  `panel::Drop` takes a group too. `tab_group::MoveGroup {direction}`
  moves the focused group past its neighbour on that side: a drop on the
  neighbour's far edge. With no neighbour there it does nothing. The
  `kyubi` preset binds it to `alt-shift-h/j/k/l`. Joining by key is
  `tab_group::Merge`, which is there already.
- **The navigator's sidebar** is neither dragged nor dropped on (D94).

Reason: the owner's request. A group's tabs belong together as often as
not, and moving them one at a time loses their order and takes as many
undos.

### D103. `just land` updates local `master` before pushing to `origin/master` (accepted)

The owner asked on 2026-12-18 that local `master` be updated first and
then pushed, instead of features landing on `origin/master` ahead of the
local `master` checkout. This amends D93's final step in
`scripts/land.py` without changing CI gating on `ci/landing`.

- **Pre-check before CI.** Before taking the `ci/landing` lock,
  `just land` checks local `master`. When landing from another branch,
  local `master` must be an ancestor of `origin/master` and any
  non-prunable worktree with `master` checked out must have no
  uncommitted changes to tracked files. Otherwise the landing stops with
  exit status 2 before pushing anything.
- **Local `master` first, then `origin/master`.** Once CI passes on
  `ci/landing`, `just land` re-checks local `master`, updates it to the
  checked commit (`git merge --ff-only` in its checked-out worktree,
  `git reset --keep` when landing directly from `master`, or
  `git update-ref` when `master` is not checked out), and only then
  pushes `refs/heads/master:refs/heads/master` to `origin`.
- **Fail closed and roll back.** If local `master` became dirty or
  diverged while CI ran, or cannot be updated cleanly, `just land` stops
  without pushing to `origin/master` and frees `ci/landing`. If the push
  to `origin/master` fails after local `master` moved, local `master` is
  rolled back to its prior commit.

Reason: the owner's request. Worktree-based threads previously moved
`origin/master` while leaving the main checkout's `master` behind,
causing stale checkouts and surprise pulls. Updating local `master`
before pushing keeps the main checkout in step with `origin/master`
while preserving D93's rule that every commit on `master` passed CI as
it is.

### D104. The owner's notes of 2026-12-18: the composer, the timeline's width and the `kyubi` preset's digit chords (accepted; its digit chords superseded by D119 on 2026-12-20)

The owner wrote these down on 2026-12-18 in a list of notes on the
running app. The rest of that list is in [TODO.md](../TODO.md) and in
Q344 to Q348.

- **The composer drops the user-ID chip.** Once a draft hides the
  placeholder, no chip with the account's user ID stands before it. The
  composer's avatar and account colour, and the status bar's user ID,
  name the account. The chip read as a mention pill and said again what
  both already say. This supersedes D92's clause "once a draft hides it,
  the account's user ID stands before the draft"; the rest of D92
  stands.

- **A direct message's composer names its people.** In a room the
  account marks as direct, the placeholder names the user IDs of the
  other members in place of the room's alias or room ID. Every other
  room keeps D92's address.

- **A timeline uses its panel's whole width.** Rows are not capped at a
  reading measure (760 px since D91's Suzuri pass).

- **The `kyubi` preset's digit chords** (D101), written as the owner
  wrote them, with `ctrl` as `secondary` the way the preset writes its
  other platform chords:

  | Keys | Action |
  |---|---|
  | `secondary-1` … `secondary-9` | the n-th space tab of the navigator |
  | `alt-1` … `alt-9` | the n-th room of the space the navigator shows |
  | `secondary-alt-1` … `secondary-alt-9` | the n-th tab of the focused tab group |
  | `secondary-shift-1` … `secondary-shift-9` | the n-th tab group of the centre (`workspace::FocusGroup`, which had `secondary-1` … `secondary-9`) |

  What counts as the n-th space and room, and where each chord holds in
  text, is Q344. The `vim-like` and `standard` presets keep
  `secondary-1` … `secondary-9` for the groups.

- **`secondary-p` opens the palette** in the `kyubi` preset, beside
  `secondary-shift-p` and `f1`. Inside the palette's input it keeps
  meaning the previous entry.

- **`secondary-t` opens a new-tab panel** in the focused tab group: a
  preview panel listing everything that opens in a tab (rooms, settings,
  the account manager, the other views), with a filter, so that a user
  can work without the navigator's sidebar. Whether a split opens it
  too, in place of a second view of the same room, is Q348.

Reason: the owner's choices. The chip, the width cap and the room ID in
a direct message's placeholder cost space or read wrongly in use; the
digit chords give each level of the navigation (space, room, tab, group)
its own modifier.

### D105. The owner's answers of 2026-12-18 to Q84, Q345, Q348 and part of Q344, and two ledgers of what checks catch (accepted)

The owner answered on 2026-12-18, and asked the same day that agents
keep a record of failed checks and found bugs.

- **Tabs by digit take `alt-shift-1` … `alt-shift-9`** (Q344, in part),
  in place of D104's `secondary-alt-1` … `secondary-alt-9`, which on
  Windows is AltGr and would stop the characters AltGr types with a
  digit on many layouts. The rest of D104's chords stand. What the
  chords count, and the shifted-digit and macOS caveats, stay open in
  Q344.
- **The room tree keeps a chevron column on every row** (Q345), empty
  for rooms, so every avatar of one depth lines up and each level
  indents by one step.
- **A split opens the new-tab panel** (Q348): both split keys put D104's
  new-tab panel in the new group, in place of a second view of the
  focused room.
- **Kani runs as a Linux CI job** (Q84), nightly or on demand, and is
  not installed on the development machine.
- **Two ledgers.** Every check that fails when its author expected it to
  pass (a test, a property test, a fuzzer, a type check, clippy, a lint
  or a CI job) gets an entry in [check-ledger.md](check-ledger.md), and
  every bug found in kyubi, however it was found, gets one in
  [bug-ledger.md](bug-ledger.md) with the check that would have found it
  first. Each entry goes in the commit that deals with it, as for the
  verification ledger (D18).

Reason: the owner's choices. The ledgers exist to show which checks
prevent bugs, so that the effort spent on checks follows evidence.

### D106. One hashed palette for people, rooms and spaces (accepted; keeping `hashed_colors` apart from the account colours superseded by D140)

The owner asked on 2026-12-18 that people, rooms, spaces and profiles
take their colours from one hashed palette.

- **The theme's palette is `hashed_colors`**, in a `[hashed]` table, and
  the `kyubi-ui` token `Tokens::hashed`. It was `[users].user_colors`
  and `Tokens::users`, a name that no longer says what it holds. A theme
  file that still says `user_colors` is to load, with a diagnostic
  naming the new key, once a theme-file loader exists; none does yet.
- **One choice colours them all.** The core's `user_colour` (component
  42, UC-1 to UC-6, unchanged and keeping its name) picks the entry by a
  seed, which the account's actor makes the same way from a sender's
  Matrix ID and from a room's ID. A room's or a space's fallback avatar
  is its initials in `background` on that colour, as a person's is,
  where it was `link` on `surface_raised`.
- **Profiles follow** when the profile switcher is built
  ([Q347](open-questions.md#for-the-user)), by a seed of the profile.

Reason: the owner's choice; the design specification already asked for
hue-hashed initials for rooms and spaces
([design/README.md](design/README.md#workspace-chrome-and-avatar-hierarchy)).

Widened by [D116](#decision-records) (2026-12-20): every element that
names an account, room or space takes its colour this way, by a seed
that adds a relative lightness and chroma to the hue, from a palette a
theme grows from its anchors.

### D107. An account whose sync stopped on an error starts it again after its own growing delay, and a lost network shows as `Offline` (proposed)

Chosen on 2026-12-18 for bug B2 ([bug-ledger.md](bug-ledger.md)), where
an account never synced again after a lost network or a sleep.
matrix-sdk-ui 0.20.0's `SyncService` ends its loop on any error, sets
`State::Error`, and must be started again by its caller
(`sync_service.rs`, its module docs and the supervisor task's loop, read
2026-12-18 in the locked registry source); kyubi started it once. The
account's actor now starts the same `SyncService` again, at times
`kyubi-core` decides
([verification.md §45](verification.md#45-sync-restarts)):

- Each report of `Error` (or of the unused `Offline`) arms one restart
  after a delay drawn from a window that doubles with each failure since
  the account's room list last ran, from 1–2 s up to 30–60 s, and stays
  there. An account never stops trying while its server accepts its
  token ([Q364](open-questions.md#for-the-user)).
- The delay comes from a seed drawn from the operating system for that
  account and that delay alone, so accounts that lose one network
  together come back at independent times (D11, as TM-9 does for the
  startup delay).
- When the delay ends, the sync is started again only if the account is
  `Syncing`, `Offline` or `Error`. A signed-out, paused, locked, stopped
  or unsupported account, and a Tor account waiting for its bridge, is
  never started by it. A restart starts the account's own `SyncService`
  on its own `Client`: it builds no client and changes no route (D6).
- The room list's `Running`, stored at the second response after a
  start, resets the count; the first response does not, so a sync that
  fails right after it still backs off (the audit's A2, 2026-12-18). A
  wake (resume from sleep, a network change) arms a restart within 0–5
  s; the platform hooks that would report one are a `TODO.md` item.
  (Since 2026-12-19 they report it: D111.)
- The service's `Running`, which `start()` sets before any request is
  sent, no longer moves an account from `Offline` or `Error` to
  `Syncing`: a sync response does (the room list leaving `Init`, `Error`
  and `Terminated`). So `Syncing`, the facts refresh of GT-13 and a
  poll's return (`sync_returned`) follow a sync that works, not each
  attempt. A start from `Starting` still shows `Syncing` at once. No
  sync report moves a Tor account waiting for its bridge; only its
  bridge does (the audit's A1).
- The shell reports an `Error` whose cause is a failed transport (no
  HTTP response: matrix-sdk's `HttpError::Reqwest`, which its own retry
  logic calls `RetryKind::NetworkFailure`) as `Offline`. That is the
  conversion of an SDK value; which state follows stays the core's
  (AS-5).

`SyncService`'s offline mode stays unused (D73, Q72): it asks every
account's server for `/versions` every second and brings every account
back within about a second, which links them (D11). D73 stands; this
record settles what it left open for an account whose sync stopped. A
restore that fails before its actor runs stays as
[Q227](open-questions.md#for-the-user) says.

Reason: restarting is what the SDK asks of its caller, and the delays
keep D11. Never giving up is the reversible choice: a limit can be added
later, while a limit now would bring B2 back for any outage longer than
it.

### D108. The log viewer: values revealed by name, the bottom dock, outline copies marked when they carry values, and a session log filter (accepted; values by name and the outline copies superseded by D155)

The owner answered Q358 to Q361 on 2026-12-18, each as the
[log viewer plan](plans/log-viewer.md) recommends.

- **Outline first, values by name** (Q358). The log viewer shows D22's
  outline: time, level, the account's `acct-id` tag, target, event name,
  and each field's name and JSON type. The user may reveal the stored,
  redacted value of a named field; the reveal holds for that panel only,
  is never saved, and is undone by hiding. A revealed value never
  reaches an accessible label, a snapshot or a log line. The account
  span's `acct` is the one value the viewer shows unasked: an `acct-id`
  is kyubi's own local name for an account, not a Matrix identifier.
- **The bottom dock** (Q359). `workspace::OpenLog` opens the viewer in
  the bottom dock the first time; it may be moved anywhere afterwards
  (D17), and a later open finds it where it is.
- **Copies are outline JSON Lines** (Q360). "Copy selected as JSONL"
  copies one outline object per record, the lines `kyubi logs` prints,
  with values only of the revealed fields. A copy that carries any value
  is marked as a secret on the clipboard (kept out of Windows clipboard
  history and cloud sync, and the macOS and Linux markers), whatever
  `privacy.clipboard.mark_messages` says; where the clipboard cannot be
  marked, such a copy is refused, never made unmarked. It is not cleared
  after `privacy.clipboard.secret_clear_secs`: it is not a key, and the
  owner asked for the marking alone. An outline-only copy is a plain
  copy.
- **A session log filter** (Q361). `log.filter` may be set at session
  scope, and the viewer sets it there: the running `tracing` filter is
  reloaded with `log.filter` as the store resolves it, which a policy
  lock still overrides, and the value is gone on restart. Directives
  that do not parse are refused before anything is written. Resetting it
  clears the session value and reloads the directives the run started
  with (D34's choice of flag, `RUST_LOG` or setting). No filter turns
  the redactor off (D34).
- **The viewer's filter is decided in the core** (D15).
  `kyubi_core::log_filter` parses the viewer's query and decides whether
  a record matches it from the record's shape: level, time, sequence
  number, target, event name, the names of its span fields and fields,
  and its `acct-id`. It reads no other value, so a filter cannot probe a
  hidden value.

Reason: the owner's choices. A log on screen shows in screenshots and
shared screens, so values appear only when asked for; one copy format
serves the user, a bug report and an agent reading it under D22; and a
session filter catches `debug` records without a restart while leaving
the saved setting alone.

### D109. Agents add Kani harnesses to shell code where a bounded check fits (accepted)

The owner asked on 2026-12-18, with Q84's answer (D105) in place, that
agents add Kani harnesses where they make sense, as a rule that binds
like the ledgers.

- **The rule.** An agent that writes or changes unverified shell code
  meeting the criteria in
  [testing-and-automation.md §9](testing-and-automation.md#9-bounded-model-checking-with-kani)
  adds a `#[kani::proof]` harness for it under `#[cfg(kani)]` in the
  same change, and lists a crate that gets its first harness in
  `scripts/kani.sh`. The criteria are, in short: code outside
  `kyubi-core` and the verified islands that does arithmetic, indexing,
  slicing, a hand-written parse or a numeric conversion on input it does
  not control, or holds `unsafe`, and whose inputs fit a small bound
  without async, I/O, FFI or GPUI.
- **Never instead of the core.** A harness checks that shell code does
  not panic, overflow or break a stated property up to a bound. It is
  not a place for a decision: code that decides over plain data still
  moves into `kyubi-core` under D15, and Verus is tried first under D18.
  A harness's result is "model-checked up to a bound", never "verified".
- **Where it runs.** Harnesses run in `kani.yml` on Linux CI, nightly
  and on demand, and gate no landing (D105). A harness that fails there
  is a check-ledger entry, and the defect it shows a bug-ledger entry.

Reason: the owner's request. Kani reaches the panics and overflow that
property tests and fuzzing sample but cannot exhaust, in the code that
D15's exception classes leave to the shell, at the cost of one nightly
job.

### D110. A restored window shows what was on screen (accepted)

The owner asked on 2026-12-18 why layouts are not saved, and answered
Q267, Q307 and Q343 the same day.

- **A save keeps what is on screen.** Every panel is saved, previews
  included, and a preview comes back as a preview of the same navigation
  panel, so the next preview from it still replaces it. Only the zoom,
  the closed-panel list, the jump list and the undo history are left
  out, as before.
- **A panel whose account is gone is dropped on load,** and the rest of
  the layout is restored. That covers an account removed or moved to
  another profile since the save, and a room its account no longer has.
  Nothing is rebound to another account. This replaces the "unavailable
  context" placeholder of Persistence for those cases.
- **Each window is saved after every edit, and when kyubi quits,** in
  `<data>/session/windows.enc`, sealed under the state key (D32), and
  restored when its accounts are known.
- **The core decides** what a save holds and what a load drops (D15);
  the shell names contexts by `acct-id` and Matrix ID only inside the
  sealed file, never in a log.

Reason: the owner's words: "restoring layout implies restoring what's on
screen; magically turning them into ordinary tabs, or just discarding
them, does not." A panel of an account that is not there can show
nothing, and refusing the whole layout for it would lose the rest.

### D111. The platform reports a resume and a network change, and every account is woken (proposed)

Chosen on 2026-12-19 for the rest of bug B2
([bug-ledger.md](bug-ledger.md)), the hooks D107 left to a `TODO.md`
item. `kyubi-platform::watch_wakes` registers with the operating system
once the window opens and calls a sink with `Resumed` or
`NetworkChanged`; the app passes each report to
`kyubi_matrix::account::wake::wake_all`, which sends every running
account `Command::Wake` (D107; verification.md §45, step 6).

- Windows: `RegisterSuspendResumeNotification` with
  `DEVICE_NOTIFY_CALLBACK` (Windows 8 and later), where only
  `PBT_APMRESUMEAUTOMATIC` (18), which Windows sends on every resume, is
  a resume; and `NotifyNetworkConnectivityHintChange`, where every
  change of the aggregate connectivity level or cost hint is a network
  change. The second exists from Windows 10, version 2004 (build 19041);
  it is looked up when the watch starts, so kyubi still starts on an
  older build, such as Windows 10 Enterprise LTSC 2019, and reports only
  resumes there (both read on Microsoft's reference pages on 2026-12-19,
  and the signatures in `windows` 0.62.2's registry source).
- Linux, macOS and the BSDs: nothing yet; a `TODO.md` item. A
  `NETLINK_ROUTE` socket on the link and address groups was built and
  dropped before landing (bug B11): the kernel also sends on them when a
  router advertisement or a DHCP renewal refreshes an address's
  lifetimes and when containers or VPNs add links, so it woke every
  account every few seconds with no change of connectivity, undoing
  D107's growing delay and bringing failing accounts back in step. A
  Linux hook needs a source that reports connectivity, or a rule in the
  core that bounds how often a wake may cut a failure's delay.
- The one choice in the shell is which power event is a resume, one
  comparison with a literal that a test pins (D88). A report's content
  is never read, so nothing reads a proxy, resolver or route from the
  system (D20); a wake changes no route (D6).
- The wakes go to every account together, which links nothing: no
  account touches the network until its own delay, drawn by its actor
  from a seed of its own, ends (SY-4, SY-8; D11).

Two limits stay open in the `TODO.md` item. A wake does nothing to a
service that still shows `Running` on a long poll the network took with
it: `SyncService::start` does nothing then, and the account waits for
the poll's own error (verification.md §45, the audit's reading). And a
failure reported after a wake replaces the wake's short delay with the
failure's longer one, since the core sizes a failure's delay without
knowing a wake is pending; a network change is when attempts in flight
die, so the order is common (the shell-reviewer's F3, 2026-12-19).

Reason: the system's own notifications are the only way to learn of a
resume or a network change without polling, and on Windows they come
only when something changed. A registration the system refuses is logged
and leaves D107's delays as they were.

### D112. The new-tab panel: one list, opened in its place, beside the start panel (proposed)

Settled on 2026-12-18 by the agent building D104's new-tab panel, where
D104 and D105 are silent; the owner has not confirmed it.

- **A view of its own, not the start panel's.** The new-tab panel is a
  view (`NewTab`) and a panel like any other: it stands in any group of
  any region beside other tabs, and is closed and moved as they are. The
  start panel stays the centre's empty state (D29): only ever the single
  panel of a centre group (invariant 9 of
  [ui-and-keyboard.md](ui-and-keyboard.md#data-model)), with no text
  field, so the bare keys and `space` sequences its hints name keep
  working in it. One view for both would make every new-tab panel a
  start panel in the glossary's sense and lift invariant 9. The two
  share their list instead: the start panel's recent contexts, once
  drawn, are the new-tab list's first section, and `secondary-t` on a
  start panel puts a new-tab panel in its place (WF-10).
- **Not a navigation panel.** It opens nothing elsewhere, so it has no
  target link and opens no previews: its role in the core is `Other`.
- **The quick switcher stays an overlay.** `switcher::Open` (not built)
  is the palette in `mode=switcher`: it opens by D17's rules, the first
  rule first, from wherever focus is, and leaves no panel behind. It
  takes its entries and their order from the same source as the new-tab
  panel, so the two never list different things.
- **What it lists.** Every room of every account of the window's
  profile, each with its account's marker, then the views that open in a
  tab while no panel shows them: the navigator, settings, the account
  manager, the log and the features view, since a second one of a view
  is no use and the sidebar keeps one navigator (component 43). The
  filter orders them by `kyubi_core::keys::rank` over the case-folded
  names, as the palette does. Threads join the list with the threads
  work ([TODO.md](../TODO.md)).
- **What is chosen opens in its place.** The chosen view takes the
  new-tab panel's place, in its group at its tab index, as one edit the
  core decides (`open_in_place`, LT-57 in
  [verification.md](verification.md)). The new-tab panel is not recorded
  among the closed panels, and D17's first rule does not apply: choosing
  a room another panel shows makes a second view of it. That keeps the
  one deliberate duplicate the split keys made before D105: split, then
  choose the room. The core makes it only in place of a panel whose role
  is `Other` or `Start`, never of a navigation panel or a timeline, and
  through its profile check (LT-49) when the shell interns profiles.
- **"Preview" read as "opened in passing".** D104 calls it a preview
  panel. The core's preview mark names the navigation panel that opened
  a panel, and none opens a new-tab panel, so it carries no mark: it is
  a preview in that what it opens replaces it.
- **`secondary-t` adds one** (`workspace::NewTab`) after the focused
  group's active tab when that group is in the centre; in a group that
  shows the start panel it takes the start panel's place. From a dock it
  goes where an open from the focused panel lands (D17), in the centre
  unless a target link names a dock, so that what it opens stays out of
  the docks unless sent there (LT-16; the audit of LT-57, 2026-12-18). A
  split of a dock group is a place made on purpose there. The split keys
  of every preset put one in the new group (D105).

Reason: the start panel's invariant and its keys argue for two views of
one list. Opening in place without the first rule is what a place made
on purpose asks for (VS Code opens a file in the focused group even when
another group shows it), and one core edit keeps it a single undo step
(D15).

### D113. A settings reader whose parser library panics refuses the file as malformed (proposed)

Chosen on 2026-12-19 by the agent fixing bug B17
([bug-ledger.md](bug-ledger.md)); the owner has not confirmed it.
toml_edit 0.25.21 panicked on a malformed file instead of returning an
error, and a settings file is read at launch, so one hand-edited or
synced file could stop kyubi before a window opens. The fix is upstream
(0.25.22); this record is the defence for the next such bug, in any of
the three formats.

- `kyubi_settings::jsonc::guarded` runs the library call of each reader
  (`parse_to_ast`, `toml_edit::Document::parse`,
  `serde_saphyr::from_str_multiple_with_options`) under
  `std::panic::catch_unwind`. A panic becomes a `SyntaxError` over the
  whole file with the message `PARSER_FAILED`, and the file is treated
  as any malformed one: its last good parse stays in effect, at launch
  the scope is empty, and the error is shown
  ([configuration.md](configuration.md#pipeline)).
- Only the library call is guarded, with `UnwindSafe` required rather
  than asserted, so the closure holds nothing but the text. The three
  libraries keep no state between calls that a panic could leave behind:
  toml_edit's and toml_parser's statics exist only under their `debug`
  feature, jsonc-parser has none, and serde-saphyr's thread-locals are
  each set back by a guard's `Drop`, which unwinding runs (their locked
  sources, read on 2026-12-19). Kyubi's own conversion of the parsed
  document stays outside, so a panic of kyubi's is not hidden.
- Release builds keep `panic = "unwind"` (the root `Cargo.toml`). The
  panic hook runs before the unwinding, so the panic is still reported.
  The fuzz targets still find such a panic: libfuzzer-sys's hook aborts
  the process before any unwinding.
- Not guarded: the editors' own library calls (`DocumentMut`,
  jsonc-parser's CST, yaml-edit's lexer), which run only after the
  guarded reader has accepted the same file in the same edit.

Reason: the parsers are libraries (EX-5) reading files anyone may have
written, and a panic there is a bug in the library, not in the file's
meaning. Refusing the file keeps kyubi running with the error in view,
which is what a malformed file gets anyway; stopping at launch leaves
the user no way to fix the file from inside kyubi.

### D114. The requesting account reads its own client again under an `OwnReadPermit` (proposed)

**Context.** The key pool needs the requesting account's own client's
current answer for a row it pools: whether it now decrypts it, refuses
it for sender trust, or still lacks its key (audit findings K-2 and K-3
of 2026-12-16, and the verus-auditor's findings on the frozen spec of
2026-12-19). matrix-sdk 0.20.0's event cache keeps the reason of the
first attempt for an event it fails to decrypt again, and its lookup by
event ID does not read an event-focused timeline's events (Q371). The
only call that gives the current answer is `Room::decrypt_event` in the
account's own client, which D46's sanctioned site confines to the pooled
decryption under a `KeyPoolPermit` issued to a candidate.

**Decision.** `Room::decrypt_event` has a second sanctioned use: the
requesting account's own client, on its own room's rows, under an
`OwnReadPermit` that the core's `own_read(facts, room, keys_live)`
issues only while `key_pool.enabled` is on for the account's profile,
another account of that profile is registered, and the account's
room-key stream is live (KS-45). The read function takes the permit by
value and lives in `kyubi-matrix/src/key_pool.rs` beside `decrypt_for`.
Without a permit nothing is decrypted again: a row the pool took keeps
the answer not known, and a sight of a row is given what the account's
client already holds, which needs no permit and sends nothing (the
reason its event cache stored, or for a row the cache does not hold
whether `Room::get_encryption_info` finds the row's session), so the
account's own backup fetch never waits for the pool. Each change of
whether a permit can be had for an account is a lag of its room-key
stream, and the reads that one change starts for several accounts go out
one account at a time, in the core's `fan_out_schedule` order (D11).
Both uses stay in that one module.

**Why.** The own read is the account's own client doing what it did at
sync, on demand; no key moves and no account decrypts for another (D46
holds). The permit keeps the read to when its answer can be used, so
with the pool off or an account alone in its profile kyubi decrypts
nothing more than the SDK does, and a refusal is never missed for want
of the key stream. A failed read can queue an `m.room_key_request` from
the account for the row's session (matrix-sdk-crypto 0.20.0
`machine/mod.rs` L2513–2527): the SDK refuses one only when a request
for that session is already stored, and stores one only when it was
made, which needs a verified own device then (`gossiping/machine.rs`
L797–818). So where the account's decryption at sync queued one, the
read sends nothing new; where it could not, the read queues the
account's first request for that session, the one its client would send
at its next failed decryption of the session (Q121's reasoning, for the
requester). Under `BackupDownloadStrategy::AfterDecryptionFailure` a
failed read would also start a backup download (`room/mod.rs`
L1981–1986); under the proposed `OneShot` mapping it does not.

**Consequences.** `clippy.toml`'s reason for
`matrix_sdk::Room::decrypt_event` becomes:

```toml
{ path = "matrix_sdk::Room::decrypt_event", reason = "only kyubi-matrix's key_pool module: a candidate under a KeyPoolPermit (D46), or the requester in its own client under an OwnReadPermit (D114)" },
```

and implementation/rust.md's sanctioned site reads:

- **Pooled decryption and the own read**: `Room::decrypt_event` only in
  `kyubi-matrix/src/key_pool.rs` (proposed): by a candidate under a
  `KeyPoolPermit`
  ([accounts-and-crypto.md](accounts-and-crypto.md#which-accounts-are-asked)),
  and by the requesting account in its own client under an
  `OwnReadPermit` (KS-45, D114). `clippy.toml` holds the entry since
  2026-12-02 (path `matrix_sdk::Room::decrypt_event`), with the second
  use in its reason since D114.

accounts-and-crypto.md's sentence "the clippy entry that confines
`matrix_sdk::Room::decrypt_event` to `kyubi-matrix/src/key_pool.rs`"
gains ", where it runs only under a `KeyPoolPermit` or, for the
requester's own client, an `OwnReadPermit` (D114)".

### D115. A redactor span covers every match that starts inside it (proposed)

Recorded 2026-12-19 for finding R-2 of the audit of 2026-12-16
([audits/2026-12-16-core-specs/R.md](audits/2026-12-16-core-specs/R.md)).
The redactor's span starts with the leftmost, longest match (LR-1) and
grows past the end of every match that starts inside it, for as long as
one reaches further; it keeps the kind of its first match, and a match
that starts where a span ends starts a span of its own (LR-10,
[verification.md §6](verification.md#6-log-redactor)). D78's answer to
Q114 is read as ending the *match* of an opaque room or event ID at the
first space or control byte. A span that starts with such a match passes
a space only where another match that starts inside it does:
`$a@b c:d.e` is one span of kind `event`, because `@b c:d.e` is a
historical user ID. `failed! retrying in 5s` keeps its text, as D78
asks.

Reason: with the scan of LR-1 alone, a match that began inside a span
kept its rest in clear (`#3:Authorization: Bearer <token>` kept the
token; a 255-byte opaque span kept the end of an `access_token=` value
it reached into), against D33 and privacy-and-security.md's "an
identifier appears as its tag, never in clear". Growing is the smallest
change under which every byte of every match is redacted, and it changes
no value whose matches do not overlap.

### D116. Identity colours on every element that names an account, room or space, grown from anchors in the theme (accepted; the rails' selection rings superseded by D127; the marker's colour as an account's colour with a switch off superseded by D140)

The owner asked on 2026-12-20 that everything with a stable ID take its
colour from that ID, as people's names do, each element on its own
setting, and chose the defaults and the palette's shape after trying
them in [the mockup](design/mockups/workspace.html) (`?hc=1` opens its
identity-colours panel).

- **The elements.** From an account's user ID: its fallback avatar,
  selection ring and selection indicator in the account rail, and the
  composer's accent bar and fallback avatar. From a space's room ID: its
  fallback avatar, selection ring and selection indicator in the space
  rail, and its name and fallback avatar at the top of the room tree.
  From a room's ID (a subspace's included): its name, fallback avatar
  and selection indicator in the room tree, on its tab and in its title
  bar, where the accent bar is the room's too. In the timeline, display
  names and fallback avatars (as built, D106) and @-mention pills.
- **Each is a setting, and all are on by default but two:** the user ID
  and the room alias in the composer's placeholder text stay in its dim
  grey, which the owner wants a placeholder to keep, and the composer's
  and title bar's accent bars already carry both colours.
- **A seed is a point the same in every theme.** The account actor's
  digest gives a hue, as today's whole degree, and a relative lightness
  and a relative chroma from other bits; each palette colour sits at its
  hue and at its lightness and chroma relative to the palette's range,
  and the nearest wins, hue counting most. An orange room stays orange
  in every theme and at every palette size, whatever the exact orange.
  This widens D106's nearest-hue rule (component 42, UC-1 to UC-6),
  which a palette of one lightness and chroma still reduces to.
- **A theme carries a few anchors**, its own feel (the eight of the
  mockup), easier to write and keep than a full list. The palette can be
  expanded from them to the largest that keeps their feel: each added
  colour lies near the lightness and chroma the anchors have at its hue,
  has the anchors' contrast on every surface, and is at least a minimum
  distance from every other colour. In the mockup's four themes, a gap
  of 0.025 in OKLab (just over the 0.02 noticeable side by side) gives
  175 to 244 colours, whose closest pairs are hard to tell apart as
  text; 0.04 gives 64 to 79 and 0.06 gives 23 to 33. Unexpanded, the
  anchors are the palette. The gap is open with the rest of
  [Q394](open-questions.md#for-the-user). Whether the theme or the user
  turns expansion on, and where the expansion runs and how the core
  checks it, are [Q394](open-questions.md#for-the-user); which border
  marks the focused panel is [Q393](open-questions.md#for-the-user).

Reason: the owner's choice. A larger palette gives fewer people and
rooms the same colour (two of six people share one with about 49% chance
at 24 colours, about 6% at 256), though only some 12 to 24 colours are
told apart at a glance whatever the size; hand-written lists drift
(today's 24 have pairs 0.007 to 0.014 apart in OKLab), and the theme's
anchors keep its feel where a list made from the background alone would
not. D106 stands for what it names; its nearest-hue rule and its list of
24 are what this record widens.

### D117. The owner's answers of 2026-12-20 to Q393 and Q394, round avatars without a ring, and the mockup as the plan (accepted; the core's expansion proposed, accepted by D120; the mockup's rail rings superseded by D127)

The owner tried [the mockup](design/mockups/workspace.html) on
2026-12-20 and asked for D116 to be built.

- **The focused panel's border takes the colour of the room it shows**
  ([Q393](open-questions.md#for-the-user)): its active tab's room, as
  the tab's selection indicator and the title bar's accent bar do. A
  panel that shows no room (the start panel, the new-tab panel,
  settings) keeps the theme's `accent`. A setting offers the accent or a
  neutral border instead.
- **The theme bounds the palette's expansion and the user turns it on**
  ([Q394](open-questions.md#for-the-user) (a)): the theme says whether
  it may expand, how far an added colour may lie from the anchors'
  lightness and chroma at its hue, and the minimum gap; the built-in
  themes use 0.04 in OKLab, which the owner tried. The user's setting is
  on by default where the theme allows.
- **The core expands the palette, in integers** (Q394 (b), *proposed*:
  chosen when building it, since the question offered three ways and
  recommended none). `kyubi-core` computes OKLab in fixed point with an
  integer cube root, so every machine gets the same palette and nothing
  new falls outside the core; its `ensures` say that the result keeps
  the anchors, that every colour meets the contrast floor on every
  surface (BC-1) and lies within the theme's band at its hue, and that
  every pair is at least the gap apart.
- **A round avatar carries no ring or border**: a person's and a direct
  room's. A selected one is marked by its row's selection indicator.
- **The mockup is the plan.** Its markers of what is built are gone; its
  defaults are D116's and this record's.

Reason: the owner's choice for the first two and the last two. For the
third, integers keep the choice of colours in the verified core (D15)
and make it the same on every platform, where floating-point cube roots
from different libraries could move a seed to a neighbouring colour.

### D118. Each profile keeps its own window layout, with what is open in it (accepted)

The owner asked on 2026-12-20 that layouts be saved per profile, and
that what is open in a window, such as a timeline's member list or the
navigator, be saved and restored the same way as its panels (D110).

- **Per profile.** `session/windows.enc` holds one saved window for each
  profile, named by the profile. A window restores the entry of its own
  profile and saves over that entry only; the other profiles' entries
  are written back as they were read. A profile with no entry starts
  from the default layout. This rests on no answer to
  [Q347](open-questions.md#for-the-user): whether switching replaces the
  window's workspace or opens another window, each profile's layout is
  in its own entry.
- **What is open.** Besides the docks' visibility, which D110 already
  saves, a save keeps each timeline panel's member list as shown or
  hidden, and for each account of the window its navigator's folds and
  browsed space. They come back with the panel or account they belong to
  and go with it: a dropped panel or a removed account takes its state
  along. A space that is gone is unfolded and not browsed.
- **Where it lives.** These are view state of a panel or of the
  navigator, not parts of the layout tree, so they stay out of
  `kyubi-core`'s `LayoutDesc` (D8, D17); the file carries them beside
  the panel or account they belong to, sealed with the rest (D32).

Reason: the owner's choice; a window should come back as it was left,
and one profile's layout must not overwrite another's.

### D119. The `kyubi` preset: one chord per app-wide action, a panel modifier, and digits by list (accepted; the chords of rooms and of tabs by digit superseded by D860, and what it says of `vim-like` by D560, both on 2026-12-23)

The owner asked on 2026-12-20 that the `kyubi` preset be vim-like only
where it acts on what has focus, and that everything acting on the whole
app, or that should work from the composer, be a chord, after familiar
prior art. The table was settled with the owner the same day. This
supersedes D101's and D104's chords for the `kyubi` preset; the
`vim-like` and `standard` presets keep theirs.

- **No leader.** The `space` sequences leave the `kyubi` preset. Every
  app-wide action has one chord or lives in the palette, and every chord
  holds in text too.

- **Bare keys only act on what has focus:** the timeline's rows (`j`,
  `k`, `g g`, `G`, `enter`, `r`, quick reactions), and the navigator's
  and member list's own keys while they have focus.

- **The panel modifier, `P`,** is `alt` on Windows and Linux and
  `ctrl-alt` (`ctrl-option`) on macOS, where `alt` alone types
  characters and `ctrl` alone edits text (`ctrl-k`, `ctrl-a`). VoiceOver
  takes `ctrl-option` chords while it runs; its users can move its keys
  to caps lock or rebind kyubi's. It acts on panels and docks:

  | Keys | Action |
  |---|---|
  | `P-h/j/k/l` | focus the group or dock that way |
  | `P-shift-h/j/k/l` | move the panel that way |
  | `P-shift-` arrows | move the whole group that way |
  | `P-v` / `P-s` | split right / down (vim's `ctrl-w v` and `s`) |
  | `P-n` / `P-r` / `P-b` | show or hide the navigator, the right dock, the bottom dock |
  | `P-m` | show or hide the focused timeline's member list |
  | `P-1` … `P-9` | the n-th room of the space the navigator shows |

- **`secondary` (`ctrl`, `cmd` on macOS) opens things and acts on the
  app:** `secondary-k` a quick switcher (Element, Slack, Discord), which
  focuses the navigator's room filter until a switcher is built,
  `secondary-p`, `secondary-shift-p` and `f1` the palette (VS Code),
  `secondary-,` settings, `secondary-f` search, `secondary-shift-a`
  accounts, `secondary-shift-m` notifications (Slack),
  `secondary-shift-o` open a layout, and `secondary-shift-h` the rooms
  outside spaces (home, after Safari and Finder).

- **Kept for muscle memory, though they act on tabs:** `secondary-t` a
  new tab, `secondary-w` close, `secondary-tab` and
  `secondary-shift-tab` the next and previous tab.

- **Digits pick the n-th item of a list, and the modifier says which:**
  `secondary-1` … `secondary-8` the first to eighth space of the rail,
  `secondary-9` the last (as browsers' last tab), and
  `secondary-shift-1` … `secondary-shift-9` the n-th tab of the focused
  group. `secondary-0` is kept free for resetting the zoom. The other
  rail buttons to come (direct messages, a server's directory) take
  `secondary-shift` letters like home.

- **Never `ctrl` with `alt` on Windows or Linux,** where `AltGr` is
  `ctrl-alt`: such a chord takes a character (`@`, `{`, `ł`) from the
  composer on many layouts. This ends D104's `secondary-alt-1` …
  `secondary-alt-9`. Chords use letters and digits, never punctuation
  that other layouts reach only through `AltGr` (`\`, `|`, `[`).

- **The palette only:** the log, features, verification, moving a panel
  to a named dock, auto-hide, resetting the layout, invites, a link's
  target and filter, and pins.

Reason: the owner's choice. One modifier per kind of thing makes the
keys guessable; chords that hold in text work where the focus usually
is, the composer; and the layouts and platforms rule out the chords that
would take characters from it.

### D120. The owner's answers of 2026-12-20 to Q396: the palette grown as built, anchors always kept, and the seed's width no privacy boundary (accepted)

The owner read the verified core of D116 and D117 (components 42 and 47
in [verification.md](verification.md)) and its readings, put to them as
[Q396](open-questions.md#for-the-user), and asked for it to be landed as
built.

- **The core grows the palette, in integers, as built**: D117's third
  point, proposed there, is accepted. The built-in themes use a gap of
  0.04 in OKLab.
- **The contrast floor of an added colour is each surface's weakest
  anchor** (Q396 (b)), not a fixed 4.5:1.
- **An expanded palette holds at most 512 colours** (Q396 (c)).
- **A theme's anchors are always kept** (Q396 (e)), even two closer than
  the gap, as `kyubi-light`'s `#3B6E09` and `#12702A` are; D117's "every
  pair is at least the gap apart" binds the added colours.
- **The focus frame keeps the built rule for now** (Q396 (d)): no frame
  on a lone centre group or on a group in a dock. The proposed
  [Focus rules](ui-and-keyboard.md#focus-rules), which frame the focused
  group always, wait on a later decision.
- **Own accounts keep their hashed identity colour** in the account
  rail, so that an account has one colour everywhere; there are no
  assigned account colours.
- **The seed's width is not a privacy boundary** (Q396 (a)). The seed
  never leaves the process: it goes from the account's actor to the
  interface and into no log, snapshot or file, and all anyone outside
  sees of it is the colour drawn, one of the palette's few dozen
  whatever the seed's width. It takes as many digest bits as the rule
  needs, beside the hue, which stays exactly as D106 makes it: four bits
  each of relative lightness and chroma from the digest's ninth byte, as
  UC-7 specifies. UC-2's reason for a narrow seed, that no wider hash of
  an ID should leave the actor, holds for the hash and not for these
  bits.

Reason: the owner's choice.

### D121. A saved layout keeps its window's size, place and state (accepted)

The owner asked on 2026-12-20 that the window's size and maximized state
be saved as part of the layout (D110, D118).

- **What is kept.** Each profile's entry in `session/windows.enc` holds
  its window's state, windowed, maximized or full screen, and its
  restored (windowed) bounds: size and position, in logical pixels, with
  the display they were on where the platform names it. A maximized or
  full-screen window keeps the bounds it returns to.
- **When.** It is saved with the rest of the entry: debounced after the
  window is moved, resized, maximized or restored, and at exit. A
  minimized window saves the state it had before; kyubi never starts
  minimized from a save.
- **Restoring.** The window opens in its profile's saved state and
  bounds. Bounds that no current display shows enough of to grab the
  window bar are placed centred on the main display, at the saved size
  shrunk to fit it. A profile with no saved window opens at the default
  size, centred, as before. Automation sessions (`WindowPresence` other
  than `Shown`) keep the default size, so screenshots stay comparable.
- **Where it lives.** View state, like D118's open state: outside
  `kyubi-core`'s `LayoutDesc` (D8, D17), sealed with the rest of the
  file (D32). It never leaves the machine (D16).

Reason: the owner's choice. A layout restored into a window of another
size is not the layout that was saved, and the size belongs with the
profile whose layout it frames.

### D122. Hint mode on `secondary-j`, over everything that can be pressed (accepted)

The owner asked on 2026-12-20 that hint mode start from a chord rather
than the bare `f`, and label everything on screen: each visible space,
room, member and so on. The chord was chosen with the owner the same
day. This amends D119's table and the hint mode of
[ui-and-keyboard.md](ui-and-keyboard.md#hint-mode).

- **The chord.** `secondary-j` (`ctrl-j`, `cmd-j` on macOS; "jump",
  after Emacs's ace-jump) starts hint mode in every preset's place of
  `f`, in the `kyubi` preset from anywhere, text included. The bare `f`
  and `shift-f` leave the `kyubi` preset. `ctrl-space` was weighed and
  left: it switches the input method on all three systems, and KT-20
  reserves it.
- **One chord.** Typing a label's last letter with `shift` runs the
  target's alternative (open in a split) where it has one, in place of
  `shift-f`; elsewhere it runs the plain action.
- **Targets: everything that can be pressed and is drawn.** Every
  element that carries a role, a label and a press action (D25) and is
  visible in the last frame is a target, so a new control gets a hint
  with no further work: the space rail's spaces and buttons, the
  navigator's account and space tabs, rooms and folds, tabs and tab
  groups, docks' controls, the member list's members, timeline rows,
  links and mentions inside messages, reactions, the composer, the title
  bar's buttons, and the buttons of dialogs and settings. A target's
  action is what a click on it does.
- **Labels.** `keyboard.hint_alphabet`'s default widens from the home
  row to the home and top rows, `asdfghjklqwertyuiop` (19 letters, 361
  two-letter labels), since KT-4 gives every label of one screen the
  same length. Assignment and narrowing stay the core's (KT-4 to KT-8,
  KT-19).

Reason: the owner's choice. A chord works from the composer, where the
focus usually is; one modifier and a home-row key is the cheapest one
free on every system; and labelling whatever can be pressed keeps hint
mode and the accessibility contract describing the same set.

### D123. Every Matrix identifier drawn as text is in the monospace face, and a sender's line shows their user ID (accepted; the sender line's widths superseded by D125, the check of another face by D1009)

The owner decided it on 2026-12-20.

- **The rule.** Every Matrix identifier the window draws as text, a user
  ID, a room alias or room ID, or a server name, is drawn in the theme's
  monospace face, wherever it stands: the member list, a timeline's
  sender line, the composer's hint, the room header's tooltip, the
  account rail's tooltip and every other tooltip that names one, tab
  titles and titles that name an account, the account manager, the
  verification and Features views, the space browser's prompts and the
  confirmations that name the sending account. Display names and room
  names stay in the text face. Where words and identifiers share one
  string, only the identifiers change face.
- **Why.** A look-alike ID on another homeserver must not pass as the
  original. In a face of one width, `rn` against `m` and `vv` against
  `w` show as a change of length, and a code face gives `0 O o`,
  `1 l I |`, `5 S` and `2 Z` shapes of their own. The identity colour
  (D116) is no defence on its own: its seed is an unkeyed hash of the
  ID, so an attacker can grind candidate IDs offline until one takes the
  original's colour, one of some 80.
- **The face is checked.** The built-in themes use Source Code Pro (D97;
  `kyubi_ui::assets::MONO`). A test reads each bundled file of it and
  checks that it says it is monospaced, that every printable ASCII
  character, all that a user ID or a server name holds, has one advance,
  and that each character of `0 O o`, `1 l I |`, `5 S` and `2 Z` has a
  glyph and an outline of its own. Both files pass. A theme or a user
  that changes the monospace face must pass the same check before it is
  used; nothing can change it yet, and the check at that point is open
  in [TODO.md](../TODO.md).
- **A sender's line shows their user ID.** In a timeline, an event panel
  and a thread, the sender's display name is followed by their user ID,
  muted and at the member list's 10 px, in the monospace face. The name
  gives way first: it keeps at least 40 px while the ID takes at most
  three fifths of the line. Past that the ID's localpart ends in an
  ellipsis and its server part, from the first colon on, stays whole,
  since that is the part a look-alike on another server changes. A
  sender who set no display name has the ID alone in the name's place,
  in their identity colour. [The mockup](design/mockups/workspace.html)
  shows the same (D117).
- **Only the drawn text carries the ID** (D92, D25). It is in no
  accessible label, `accessibility_id` or snapshot. A sender who set no
  display name is "A sender without a display name" in a row's label, in
  what the announcer says and in a fallback row's stub, which until now
  took the user ID that stood for the name (bug B81).
- **The colour seed is tested for separation.** A property test draws
  random user IDs and, for each, a look-alike by one edit (`m` to `rn`,
  `l` to `1`, `o` to `0`, `w` to `vv`, a changed or an added top-level
  domain, an extra hyphen), and checks over each built-in palette, grown
  and not, that a look-alike lands on its original's colour, and on one
  of the two colours nearest it in Oklab, as often as an unrelated ID
  would, within Chernoff's two-sided bound at odds of about one in a
  billion a check. The chance is `Σ p²` over the colours' shares of the
  seeds, not one in the palette's size, since the rule gives the colours
  unequal shares.

Reason: the owner's choice, for the reason above. Splitting the ID at
its colon, where the owner asked that the server part stay visible where
possible, was chosen when building it: a middle ellipsis would cut a
long server name too, and CSS, in which the mockup is drawn, has none.

### D124. Characters outside ASCII in an identifier are drawn escaped, decided in the verified core (accepted; the ASCII controls and the tooltip superseded by D130)

The owner answered Q397 on 2026-12-20.

- **The rule.** Wherever D123 draws a Matrix identifier as text, each of
  its characters above U+007F is drawn as `U+` and its code point in
  uppercase hexadecimal, at least four digits (`U+0430`, `U+1F600`), in
  the monospace face on a tint that sets it apart from typed text. ASCII
  characters are drawn as they are. A look-alike in another script, such
  as `#rооm:server` with Cyrillic `о`, which no face tells apart from
  `#room:server`, then reads `#rU+043EU+043Em:server`. Whether ASCII
  control characters, which a room alias may hold and which draw as
  nothing, are escaped too is [Q398](open-questions.md#for-the-user).
- **The original is a tooltip away.** Where an escaped identifier is
  drawn in an element that can carry a tooltip (a timeline's sender
  line, the member list), the tooltip shows the identifier as written. A
  tooltip that names an identifier draws it escaped and then as written.
  The tooltip is drawn text only; labels, `accessibility_id`s and
  snapshots still hold no identifier (D92, D25).
- **Decided in the verified core** (D15). Which characters are escaped
  and how is a choice over plain data, so it is `kyubi-core`'s, proved
  as component 48, "Identifier escapes"
  ([verification.md](verification.md#48-identifier-escapes)). It gives
  an identifier as pieces, each a run of ASCII drawn as it is or one
  escaped character, and proves that every drawn character is ASCII,
  that the pieces' originals make up the identifier, that each escape
  reads back to its character, that ASCII input is one piece drawn
  unchanged, that only characters above U+007F are escaped, and that two
  identifiers drawn as the same characters in the same styles are one,
  even drawn in parts cut between characters, as the sender line draws a
  user ID's two halves.
- **Why pieces, not a string.** The owner asked that the output be
  ASCII, round-trip, and leave ASCII unchanged. A plain string cannot do
  all three: an escaped identifier and the ASCII text it escapes to
  would draw alike, so the drawing could not be read back. The pieces
  carry which characters are escapes, and the tint draws it.

Reason: the owner's choice, on the recommendation in Q397. `U+` and the
code point, rather than `\u{..}` or punycode, because it is the notation
Unicode's own charts use and needs no knowledge of a programming
language to read.

### D125. A timeline row's head stands on one baseline, with the time at its right edge (accepted; how the texts reach the baseline superseded by D126; the marks after the time superseded by D138)

The owner reported two bugs and asked for a change on 2026-12-20. This
supersedes D123's widths for the sender line; the rest of D123 stands.

- **The time stands at the right edge.** A row's head draws the sender
  line on the left and the time, with the row's marks (edited, pinned,
  the pool badge, the send state), flush right. The sender line takes
  the free space between.
- **The ID is cut only when the row has no room.** The display name and
  the user ID are drawn whole whenever they fit the sender line. When
  they do not, the name gives way first, down to 40 px; only then is the
  ID cut, its localpart ending in an ellipsis and its server part, from
  the first colon, staying whole. D123's cap of three fifths of the line
  is gone: it was taken of a line as wide as its contents, so it cut IDs
  in rows with room to spare (bug B83). The order is exact: the ID never
  shrinks and is held to the line less the name's least width and the
  gap, which the line reserves as padding and the name takes back with a
  negative margin.
- **One baseline.** The name, the ID and the time stand on one text
  baseline. GPUI gives its layout engine no text baseline, so aligning
  by baseline lines up the bottoms of the texts' boxes, and texts of
  different sizes then stand at different heights (bug B82). Every text
  of the head has one line height, 18 px, and is moved down by the
  distance between its baseline and the lowest one, computed each frame
  from the text system's metrics of its face and size (`kyubi-ui`'s
  `workspace/head_line.rs`, EX-1). GPUI's `TextSystem::baseline_offset`
  is not used: it reads the font metrics' descent, which is negative,
  where the line GPUI paints with has it positive.
- **Checked by text geometry.** View tests read where each text was laid
  out: every text of a head stands on one baseline at a wide and a
  narrow width, and, over seeded draws of names, IDs and widths, an ID
  is cut only where its row has no room for it. They open the bug
  ledger's family G.

Reason: the owner's report and request. Exact order rather than flex
weights because GPUI truncates as soon as a text is any fraction of a
pixel too wide, and weights give the ID a small share of every
shortfall.

### D126. A row head's texts are painted on one device pixel row, placed after shaping (accepted)

On 2026-12-21 the owner found D125's head still off: in CI screenshots
the ID and the time stood one device pixel below the name (bug B82,
reopened). D125 moved each text down by a margin worked out from the
font's metrics; layout rounds margins to whole pixels, and GPUI paints a
line's baseline from the line *as shaped*, whose ascent and descent are
not the font's (DirectWrite counts the line gap into the descent; a
fallback face for one glyph raises a whole line's ascent). This
supersedes D125's way of reaching one baseline; the rest of D125 stands.

- **One layout is not possible.** The owner asked for the name and the
  ID as one text layout with styled runs. gpui-pre 0.3.14's `TextRun`
  and `HighlightStyle` carry a face, weight and colour but no size, so
  one layout cannot hold the 13-pixel name and the 10-pixel ID; drawing
  both at one size would undo D123's look.
- **Placed after shaping instead.** Every text of the head (the name,
  both halves of the ID, the time and the marks) stands in a box at the
  head's top, with no margin, and is drawn by `OnBaseline` (`kyubi-ui`'s
  `workspace/head_line.rs`), which wraps GPUI's `StyledText`. The text
  is laid out and cut as it would be alone; when it is placed, the
  wrapper reads the shaped line's own ascent and descent and moves the
  line so that the baseline GPUI paints falls on one device pixel row:
  the head's top plus one baseline for every face, rounded to the device
  pixel. Every text of a head therefore shares the row by construction,
  at any scale factor or text size, whatever the platform's shaper
  reports. The ID keeps its own box, so its tooltip (D124) and D125's
  cutting order stand.
- **Checked by device rows, with no tolerance.** A view test reads the
  device row each text's baseline is painted on, from the laid-out line
  GPUI paints, at scale factors 1, 1.25, 1.5 and 2 and four text sizes,
  and requires one row; and an ink profile of CI screenshots measures
  the drawn glyphs.

Reason: the owner's report, which named the tolerance the earlier test
allowed as what let the bug through. A wrapper rather than a
hand-written text element because GPUI's own `StyledText` keeps
truncation, escapes' tints and hit testing as they are.

### D127. No selection ring in the rails, and an account's colours wait for its user ID (accepted; the colours with a switch off proposed, accepted by D140; extended by D128)

The owner asked on 2026-12-21 for two changes. This supersedes D116's
and D117's selection rings in the account rail and the space rail; the
rest of both stands.

- **No ring in the rails.** A chosen account in the account rail and a
  chosen space in the space rail are marked by their selection
  indicators (and the raised tile under them) alone; the owner found the
  ring unnecessary beside them. The switches
  `appearance.identity_colours.account_rail_ring` and `space_rail_ring`
  are gone. Nothing replaces them, so a settings file that still sets
  one gets the reader's `unknown-key` warning, which the editor can
  remove, and no migration. An account that does not sync keeps its
  dashed edge, in the theme's border colour, as a state rather than a
  selection.
- **The presence dot is an identity element.** The dot at an account
  avatar's upper left (a panel of the account open, filled while one is
  on screen) was drawn in the account marker's colour, so it never took
  the user ID's colour the avatar and the indicator beside it took (bug
  B87). It takes the account's identity colour behind its own switch,
  `appearance.identity_colours.account_rail_presence`, on by default.
- **The seed is the user ID's as soon as the ID is known.** An account's
  seed is computed from its user ID, read with its keys from the stored
  session or named by its own profile, whichever comes first, rather
  than taken from the profile alone.
- **Neutral before the ID, and with a switch off** (*proposed* for the
  switch off). An account's element that does not take its identity
  colour is drawn neutral: a fallback avatar as a plain raised tile
  under muted ink, as D116's settings already describe a switch off; a
  mark (the rail's indicator and presence dot, the composer's accent
  bar) in the theme's muted text colour. Before, both cases drew the
  account marker's colour, which at startup is a colour the account then
  leaves. The core's UC-13 already answers "the theme's colour" for both
  cases alike, so the shell draws one colour for both; telling them
  apart would widen UC-13. Avatars drawn as no element of D116 (tabs,
  the account manager) and the title bar's accent bar with its switch
  off keep the marker's colour, which no user ID decides.

Reason: the owner's choice for the rings. For the colours, the owner
asked that an account's colours follow its user ID and be neutral, not
guessed, before it is known; the marker's colour is the account's
registry place, not its ID, so drawing it first and the ID's colour
later is the change the owner saw.

### D128. The space rail's dots in the space's colour, and the focused panel's frame one dashed pixel (accepted; its dashed frame superseded by D141 on 2026-12-21)

The owner asked on 2026-12-21, as part of the same feature as D127, for
two more changes. D127 had landed and is accepted, so they are recorded
here rather than added to it.

- **A space's unread dot takes its colour.** The dot on a space in the
  space rail says that a room in it is unread; it was the theme's muted
  grey on every space, and the accent's highlight colour where a room
  mentions the account. A plain unread dot now takes the space's
  identity colour behind its own switch,
  `appearance.identity_colours.space_rail_unread`, on by default, as the
  account rail's presence dot takes the account's (D127); off, it is the
  muted grey again. A mention keeps its meaning: its dot keeps the
  highlight colour and is 9 px across against a space's 7, so the two
  differ by size and not by hue alone, whatever the space's colour.
- **The focused panel's frame is one pixel, dashed.** The owner found
  the frame distracting. It stays on the group's own edge, one pixel at
  scale 1 and scaled with the display (`border_1`, as before), and is
  now drawn dashed: gpui-pre 0.3.14 has `BorderStyle::Dashed`
  (`Styled::border_dashed`), whose shaders draw dashes twice the
  border's width with a gap of one width (`gpui-pre-windows`
  `shaders.hlsl`, read 2026-12-21). D117's colour rule and the core's
  rule for when the frame shows (UC-12) stand. The navigator's target
  beacon of the mockup stays distinguishable: it stands 3 px inside the
  panel, is 1.5 px wide with longer dashes, is always in the
  `focus_ring` colour, and carries its "Opens here" tag.

Reason: the owner's choice. A mention's colour carries meaning, so it is
kept and told apart by size, which WCAG 2.2 SC 1.4.1 asks of a
difference that would otherwise rest on colour.

### D129. A nine-stroke mark for small sizes (accepted)

The owner said on 2026-12-21 that the icon is hard to read at small
sizes and asked for an abstract version that keeps its concept, nine
tails in place of Element's four lines. Over two rounds of drawings
rendered at 16 to 48 px the owner chose nine bushy strokes. This
supersedes D98's monochrome mark; the detailed icon, crest, logotypes
and mascots stand.

- **The mark.** Nine tails turn clockwise around an open centre, each
  swelling from a thin root to a round end, nine copies of one tail 40°
  apart with clear gaps between them, so it reads as a starburst rather
  than a disc or a saw blade at 16 px. `scripts/make-small-mark.py`
  draws it from a handful of parameters and is its source.
- **One colour.** `docs/design/brand/kyubi-icon-mono.svg` and the
  bundled `kamon.svg` are the mark in `currentColor`; the window bar
  draws it at 18 px as before.
- **The application icon at 48 px and below** is the mark in seal amber
  (`#EA742E`) on an ink tile (`#1B1D1F`), filling 90% of it
  (`kyubi-icon-small.svg`). The detailed fox icon (`kyubi-icon.png`)
  stays at 64 px and above, where its head and tails can be told apart;
  `kyubi.ico` carries both.

Reason: the detailed icon's tails are thin and striped and its fox fills
about 10 of 16 px inside a rimmed tile, so below 32 px it is an orange
smudge. The owner preferred separate strokes, which recall Claude's
mark, to a white-tipped version and to a swirl with pointed tails, and
asked for more fur than even strokes.

### D130. Control characters in an identifier are escaped too, a tooltip names each escaped character, and an identifier wraps whole (accepted)

The owner answered Q398 and Q399 on 2026-12-21, and asked that an
identifier never break across lines. This supersedes D124 in part: where
D124 draws every ASCII character as it is and shows an escaped
identifier "as written" in its tooltip. The rest of D124 stands.

- **Controls are escaped (Q398).** The ASCII C0 controls (U+0000 to
  U+001F) and DEL (U+007F) are drawn as `U+` and their code point, on
  the tint, like the escapes above U+007F. Printable ASCII (U+0020 to
  U+007E) is drawn as it is. Identifiers do hold controls: a historical
  user ID's localpart and a room alias's or room ID's localpart may hold
  any code point but `:` and NUL (spec v1.17, Appendices, read
  2026-12-21 by the verus-auditor; `ruma-identifiers-validation` 0.14.1
  refuses only those two). NUL is escaped too, since the rule takes any
  text. Component 48 is restated and proved again: every drawn character
  is printable ASCII, each escape reads back to its character, printable
  ASCII is one piece drawn unchanged, and a piece is escaped exactly
  when it stands for one character outside printable ASCII
  ([verification.md](verification.md#48-identifier-escapes)). Whether a
  space, which is printable and so drawn as a gap, is marked is
  [Q400](open-questions.md#for-the-user).
- **A tooltip names each escaped character (Q399).** Where a tooltip
  names an identifier that holds an escape, it gives the text as drawn
  and then one line for each character escaped in it, once, in order:
  the escape as drawn, in the monospace face on the tint, then the
  character's Unicode name, such as `U+200B ZERO WIDTH SPACE` or
  `U+0430 CYRILLIC SMALL LETTER A`. A control, which has no name, takes
  its first `control` alias from Unicode 17.0's `NameAliases.txt`
  (`U+0009 CHARACTER TABULATION`), and the three C1 code points without
  one take their `figment` alias. A character with neither has its
  escape alone. The line that showed the identifier as written is gone:
  written out, a line feed in an identifier could forge a line of the
  tooltip and a bidirectional control could reorder it, and the names
  say what each escape stands for. The names are Unicode data, looked up
  in the shell from a library's tables (EX-3; `unicode_names2` 4.0.0,
  Unicode 17). The tooltip is drawn text only (D92, D25).
- **An identifier wraps whole.** Where text that holds identifiers may
  take more than one line (the composer's hint, the timeline's and the
  space browser's dialogs, the thread composer's note, account markers,
  and a name that is a user ID), an identifier never breaks inside
  itself: one that does not fit on its line moves to the next whole, and
  one wider than a line is cut by D125's rule, its localpart ending in
  an ellipsis while its server part stays whole. The text is laid out as
  words that wrap between one another, each word a box that cannot
  break, with an identifier and any punctuation that clings to it in one
  word, so layout keeps the rule rather than an estimate of widths. The
  pieces of a line, in the sans and the monospace face, are painted on
  the line's one baseline as D126 paints a row head's. Where a text may
  break is line breaking over plain data (EX-2), in `kyubi-ui`'s
  `workspace::id_words`, checked exhaustively over every short text
  where Kani did not finish (D109). The composer's hint shows two lines
  at most; it no longer ends in an ellipsis.

Reason: the owner's answers, on the recommendation in Q398 and, for
Q399, the owner's choice of names over isolating the identifier as
written. The whole-identifier rule is the owner's request: GPUI's own
wrapping breaks a line inside an identifier wherever Unicode's line
breaking allows (after a `-` or `/`) or, with no such place, between any
two characters.

### D132. Sending one message to several rooms (accepted)

The owner asked on 2026-12-21 for a way to send one message to several
rooms at once, chosen by the workspace's relations or across all rooms,
asking before sending through more than one account, and answered
[Q402 to Q410](open-questions.md#for-the-user) the same day. The design
is [plans/multi-room-send.md](plans/multi-room-send.md); nothing is
built.

- **`/broadcast` and a picker.** `/broadcast <text>` (Q402), or
  `broadcast::Open` on `secondary-shift-enter` from a composer, opens an
  overlay whose tree holds the window's relations (this tab group, what
  is shown, everything open) and each account of the profile with its
  spaces, subspaces, rooms outside spaces, direct messages, and the
  threads open in a panel (Q409). Every leaf is one (account, room) or
  one open thread; one room listed twice is one checkbox; a parent
  checks everything eligible beneath it. The composer's own room, or its
  thread, starts checked (Q404).
- **Flags.** `--group`, `--shown` and `--open` send to a relation
  without the picker, never without the confirmation below (Q403).
- **Who may receive.** Joined rooms that are not spaces and have no
  tombstone, where the account may send the type the server will see
  (`m.room.encrypted` in an encrypted room), whose account is online,
  and for a thread where the threads module is active. A room goes
  through one account at a time: checking it through another moves it
  there, and a flag keeps the composer's account, else the first in the
  rail's order (Q406).
- **What is sent.** The composer's message once per target, built under
  that room's settings: mentions as mentions in every target (Q407), an
  attachment processed and reviewed once and uploaded by each target's
  account (Q410), and in a thread target as a reply in that thread. No
  other relation; no polls.
- **Asking.** More than one account asks first, by
  `broadcast.confirm_accounts` (`ask` by default, profile scope), in a
  dialog that names every account, says how they can be linked, and
  confirms or cancels (Q405); so does a target whose
  `composer.confirm_send` asks, and the one dialog counts for it.
- **No delay** (Q408). Every account starts at once and sends its rooms
  one at a time, each after the previous send's outcome, to stay under
  the homeserver's rate limit. This sets D11's jitter aside for a
  broadcast: the same text links the accounts however the sends are
  timed. One run at a time per profile, as D70 holds one send; failures
  are kept and retried only on request; a stop or a quit ends the run
  after the sends in flight, and nothing records it.
- **Placement.** The decisions are `kyubi-core::broadcast` (BR-1 to
  BR-13 in the plan, for the verus-specifier); the command, actions and
  settings are a `broadcast` feature module's (`features.broadcast`, on
  by default); the picker and the run are hosted in `kyubi-ui`; the
  actor sends one message at a time under the send-as check. Nothing on
  the wire names it (D23).

Reason: the owner's request and answers. One picker covers every
relation the owner named with one checkbox model, and the flags reach
the common relations in one line. The acting accounts are named on every
row and in the confirmation (D38), which is what protects them here:
D11's delays hide that two accounts act together, and a broadcast says
so in its text.

Since 2026-12-22 the exception to D11 is not needed: a broadcast stays
within the window's profile, where [D134](#decision-records) promises
nothing about timing.

### D133. Emoji are drawn in an emoji face chosen by the verified core, with Twemoji and OpenMoji bundled (accepted)

The owner reported on 2026-12-21 that a heart reaction draws as a
monochrome symbol on Windows while other emoji are in colour, that
Windows draws no country flags, and asked for the heart to be fixed and
for Twemoji and OpenMoji to be bundled
([research of that day](research/2026-12-21-emoji-and-icon-sets.md)).

- **Why the heart is a symbol.** Kyubi sends `U+2764 U+FE0F`, but the
  bundled text face, Source Sans 3 (D91, D97), has its own glyph for
  `U+2764` and ignores the variation selector, and GPUI takes another
  face only for a character the first one lacks. So do `☺`, `✔`, `‼`,
  `⁉`, `™`, `©`, `®`, `▶` and `↔` with `U+FE0F`.
- **The rule.** Text is split into grapheme clusters, and each is drawn
  as emoji or as text, by a simplification of Unicode's presentation
  rules (UTS #51). A cluster is emoji when its first character has
  `Emoji=Yes`, the next is not `U+FE0E`, and either the first has
  `Emoji_Presentation=Yes`, or the next is `U+FE0F`, or the cluster
  holds a keycap (`U+20E3`), an emoji modifier (`U+1F3FB` to `U+1F3FF`),
  a zero-width joiner or a tag character (`U+E0020` to `U+E007F`). Every
  other cluster is text and keeps the face it had. Consecutive clusters
  with the same face are one run. Where the simplification differs from
  Unicode, it is kept on purpose (the audit of 2026-12-21 found both):
  `U+FE0E` makes any emoji text, also after a character Unicode lists no
  text sequence for (`U+1F600 U+FE0E`), and a mark after any `Emoji=Yes`
  character makes the cluster emoji, also where Unicode defines no
  sequence (`U+2764 U+1F3FD`). Both are rare, and both keep the rule to
  the two properties the shell reads.
- **Reaction keys** (the owner's answer to
  [Q411](open-questions.md#for-the-user), 2026-12-21). In a reaction
  key, a cluster whose first character has `Emoji=Yes`, is not ASCII,
  and is not followed by `U+FE0E` is emoji even without `U+FE0F` or
  `Emoji_Presentation`, so a bare `U+2764` reaction shows in colour.
  Every other cluster of a key, and all message text, names and the
  picker, follow the rule above.
- **The setting.** `appearance.emoji` is `system` (the default),
  `twemoji` or `openmoji`. `system` draws emoji in the platform's face
  (Segoe UI Emoji, Apple Color Emoji, Noto Color Emoji); the other two
  in the bundled face.
- **Flags.** Where the platform's face has no country flags (Windows), a
  flag under `system` is drawn in Twemoji. A flag is two regional
  indicators, or `U+1F3F4` followed by tag characters.
- **Where a bundled face is not drawn in colour.** gpui-pre 0.3.14, on
  which this was built, draws a bundled COLRv0 face in colour on Windows
  only: on macOS and Linux it takes colour only from Apple Color Emoji
  and Noto Color Emoji, by name. There, `twemoji` and `openmoji` draw as
  `system`, and flags stay with the platform's face, which has them,
  until a screenshot shows that gpui 0.3.0 (D137), which reads colour
  from the font's tables, draws them (`TODO.md`). A platform whose face
  lacks flags while bundled faces are not drawn keeps its own face for
  flags too; no platform kyubi supports is such.
- **Decided in the verified core** (D15). Which clusters are emoji and
  which face each run takes is a choice over plain data: component 50,
  "Emoji presentation"
  ([verification.md](verification.md#50-emoji-presentation)). The shell
  supplies each character's code point, its `Emoji` and
  `Emoji_Presentation` properties and whether it starts a grapheme
  cluster, from `unicode-properties` and `unicode-segmentation` (EX-3),
  whether the text is a reaction key, the setting, and two facts of the
  platform: whether bundled colour faces are drawn and whether the
  platform's face has flags.
- **The bundled faces**
  ([dependencies.md](dependencies.md#bundled-fonts)). Twemoji 17.0.3
  (graphics CC BY 4.0), built as a COLRv0 font by
  `scripts/build-twemoji-font.sh` from the project's SVGs, since no
  current font build exists; OpenMoji 17.0.0's COLRv0 font, unmodified
  (CC BY-SA 4.0, which may be used one way in GPLv3 work; kyubi is
  GPL-3.0-or-later). Both need their authors named, which `LICENSES/`,
  `REUSE.toml` and the bundled-fonts table do.
- **Where it applies.** Message bodies, reaction keys, the reaction
  picker, and display names and room names drawn through kyubi's own
  text elements. The composer is gpui-component's input, which kyubi
  does not lay out, and keeps the platform's behaviour (`TODO.md`).

Reason: the owner's request. The split follows Unicode rather than a
list of code points, so in message text a heart sent without `U+FE0F`
stays text as the sender's own client would show it, and one with it is
emoji whatever the text face holds. A reaction key is meant as an emoji,
so there a bare heart is emoji too (Q411). `system` stays the default so
that kyubi looks like the platform until the owner chooses otherwise.

### D134. Profiles keep accounts apart, and only an activated profile connects (accepted)

The owner proposed the model on 2026-12-21, answering part of
[Q347](open-questions.md#for-the-user), and accepted it on 2026-12-22
with delays inside a profile off by default and turned on for a profile
or for one account. It replaces what D11 says of accounts in different
profiles, makes D11's delays within a profile a choice, and narrows
D73's launch to one profile. D37 and D79 stand.

- **The boundary.** Accounts that must not be linked go in different
  profiles. No action, setting, schedule or store reaches the accounts
  of two profiles, and an event that moves several profiles at once
  without the user spreads them apart. Within one profile kyubi does not
  promise that its accounts cannot be linked by timing.
- **Activation.** A profile's accounts connect only once the user
  activates the profile. Launch activates one profile at most (D241).
  Activating another leaves the active ones running. An active profile
  runs until the user disconnects it or kyubi quits; closing or
  switching its window does not disconnect it.
- **Where the user acts, no added delay.** Activating and disconnecting
  fall at a time of the user's choosing, which a random delay would
  barely blur.
- **Where no person acts, delays between profiles.** After a resume or a
  network change every account waits its own independent delay (D107,
  D111), which keeps profiles apart too, whatever the choice below says.
  So does a Tor account's gate after a helper restart (TM-10). A quit
  with several active profiles stops them one at a time, in a random
  order and with random gaps, within a bounded total.
- **Within a profile, by choice.** `privacy.timing.within_profile` (off
  by default; the application, a profile or an account may set it) gives
  an account its own start delay when its profile is activated and its
  own stop delay when it is disconnected, each up to
  `privacy.timing.startup_delay_max_secs`. An account without it starts
  and stops at once, and says nothing about one that has it: the delay
  of each is its own seed's alone.
- **Kept from D11 in every profile.** Receipts and typing notices go
  only from the focused panel's account, one account per action stays
  the rule, and a schedule that exists for another reason (a key-pool
  read, a rotation's phase) keeps its gaps.
- **Not covered.** A shared address, a shared homeserver and the user's
  own back-and-forth between profiles can still link them. Kyubi says so
  where profiles are made, and warns when two active profiles use one
  route (Q415).

Reason: the owner's model. A profile is already where accounts are kept
apart on screen; making it the unit of connection gives a boundary the
user chooses and can see, where random delays between accounts that run
side by side only weaken a correlation they cannot remove.

### D135. Decrypt from any device by default, with the SDK's shield before the row's time; `encryption.send_to` registered (accepted)

On 2026-12-21 the owner reported that kyubi did not show messages from
"unverified" devices, and asked that it decrypt them and show a warning
icon before the timestamp instead, and that whether kyubi sends to such
devices be a setting. Each account's client was built with
`encryption.receive_from = cross-signed-or-legacy` (MSC4153's
recommendation), under which matrix-sdk-crypto 0.20.0 refuses an event
from a device its owner has not cross-signed
(`check_sender_trust_requirement`), and the room-key recipient strategy
was fixed at `IdentityBasedStrategy`.

- **Receive from any device by default.** `encryption.receive_from`
  defaults to `any-device` (`TrustRequirement::Untrusted`). It stays
  `tighten-only` and account-scoped, so an account, a profile or the
  application can still require `cross-signed-or-legacy` or
  `cross-signed`; with the default at the least safe end, every layer
  can only tighten it. The key pool's policy (KS-22) is unchanged: it
  reads the value each client was built with.
- **The shield is drawn.** A timeline row's head draws the shield
  matrix-sdk-ui gives the event (`get_shield(false)`, already carried in
  `RowSource::shield`) before the time: red in the theme's danger
  colour, grey muted, with words for its code in a tooltip, in a
  `Status` node `kyubi.panel.<view>.<p>.row.<k>.shield`, and at the end
  of the row's label. A row without a shield draws nothing. A row the
  key pool shows from another account's keys draws the decrypting
  account's view of the sender (`to_shield_state_lax` of the state its
  client reported), since that row has no SDK shield of its own. A
  message from an unsigned device is red (`UnsignedDevice`), from an
  unknown device red, from an insecure key source grey. kyubi neither
  hides nor downgrades a shield (accounts-and-crypto.md, Shields).
- **`encryption.send_to` is registered**, account-scoped and
  `tighten-only`, ordered `verified-devices` ⊑ `cross-signed-devices` ⊑
  `all-devices` and mapped to `OnlyTrustedDevices`,
  `IdentityBasedStrategy` and `AllDevices`. Its default stays
  `cross-signed-devices`, what kyubi sent with before. The SDK also uses
  the strategy for MSC4268 history bundles sent on invite. Like
  `encryption.receive_from` it is read when the account's client is
  built.
- **An undecryptable row says why** (asked by the owner the same day).
  The row reads matrix-sdk-ui's `UtdCause` into `RowSource::utd` and
  says which case it is: the key not yet arrived, sent before the
  account joined, history without a usable backup, the key withheld by
  the sender (for this device's trust, or otherwise), refused by this
  account's own `encryption.receive_from` (unsigned device, unknown
  device, changed identity), or malformed. The cause is worked out once
  from the first attempt and the SDK checks trust only after a Megolm
  decryption succeeds, so where the key pool's fresh read of the row
  (`Room::decrypt_event`) answers `SenderIdentityNotTrusted`, the row
  says it was refused by the trust setting.

Reason: the owner's request. A message hidden for its device's trust
tells the reader nothing about why; shown with the SDK's own warning, it
can be read and judged. Sending stays at the MSC4153 default because the
owner asked only for the choice.

### D136. Formatted bodies laid out as HTML lays them out, with highlighted code and a fuller source panel (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 that a message be drawn from its
`formatted_body` as HTML lays it out: the line breaks a sending client
writes between tags must not show as empty lines, while `pre` and `code`
keep theirs; that everything the specification allows, and what clients
commonly add, be drawn; that code naming a language be highlighted; that
the source panel show its JSON in the monospace face, highlighted, with
the encrypted event beside the decrypted one; and that a formatted body
be drawn formatted wherever an event carries one, threads and media
captions included.

- **White space.** Outside `pre` and `code`, the parser writes each run
  of ASCII white space as one space (`kyubi-matrix`'s `html.rs`), and
  the renderer drops a space that would open a line or follow a space,
  and the spaces and line breaks that end a block; a block left with
  nothing but white space is not drawn. Inside `pre` and `code` the text
  is kept as sent, but for the line breaks that end a code block. This
  is HTML's normal white-space processing, part of reading the wire
  format (EX-5), so it stays in the shell; the sanitizer
  (verification.md §16) is unchanged and sees the collapsed text.
- **Small text and other client additions.** A `-#` line, as Sable sends
  it, is a `sub` that holds the whole line (its `data-md="-#"` is
  dropped by the allowlist); a block whose text is all superscript or
  subscript is drawn small and muted. A superscript or subscript inside
  a line is drawn fainter, since GPUI draws one size a text
  (**proposed**). A Discord-style `||spoiler||` arrives as
  `span data-mx-spoiler` from the clients and bridges that offer it
  (Cinny, mautrix-discord), which kyubi already masks; received text is
  not parsed for `||` (**proposed**).
- **Highlighting.** A code block whose `code` names a language the core
  keeps (HS-2) is highlighted with `syntect` and bat's syntax collection
  (`two-face`), pure-Rust regexes, on the background executor with the
  rest of the parse; a block over 32 KiB, or a language neither knows,
  stays plain. The TextMate scopes are reduced to five classes coloured
  from the theme's existing tokens: keywords in the accent, strings in
  the success colour, constants in the warning colour, comments muted
  and italic, names in the link colour (**proposed**).
- **Source panel.** The JSON is written out from the parsed value with
  each token's class, in the monospace face: keys as names, strings,
  constants, and muted punctuation. For an encrypted row the panel heads
  the original JSON "Decrypted event" and asks the account's homeserver
  for the event as it was sent (`GET /rooms/{roomId}/event/{eventId}`,
  egress row 1, through the account's actor, which names the event from
  the row), since matrix-sdk 0.20 keeps no ciphertext after decrypting
  (`DecryptedRoomEvent` holds the decrypted event alone). Opening the
  panel asks, once the layout has opened it; nothing else does, and an
  ask that failed is made again only on a later opening (**proposed**:
  an automatic request on opening rather than a separate action, and
  this rule in the shell rather than the core). The request is retried
  briefly, and the actor keeps its task, so removing the account ends
  it. Copying copies what the panel shows.
- **Where.** A media message's formatted caption is parsed and drawn as
  a text message's body is, and its spoilers mask and reveal the same
  way. Thread panels and the event panel draw a message's rich text read
  only: its links are drawn but take no click, and its spoilers stay
  masked, since `timeline::OpenLink` and `timeline::ToggleSpoilers` act
  on a timeline panel (**proposed**; superseded by D382 on 2026-12-22:
  they act there too). The pinned list and reply previews stay one line
  of plain text.

Reason: the owner's request. The white-space rule is the one every
browser applies, so a message reads as its sender's client showed it;
keeping it in the parser leaves the verified sanitizer and its proofs as
they are. `syntect` with `two-face` is the pair `gpui-component`'s own
optional highlighter uses, so it adds no second approach, and its
pure-Rust regexes need no C library on any platform. Fetching the
encrypted event from the account's own homeserver is the only way to
show it with the SDK as it is, and it tells that server nothing it does
not hold but that the panel was opened.

### D137. GPUI from the official crates.io release that gpui-component pins (accepted)

The owner chose it on 2026-12-21, on the migration plan of that day.
Supersedes D2, and D86, whose Windows shader workaround the new
`gpui_renderer_d3d11` no longer needs.

- **The pins.** `gpui`, `gpui_platform` (features `font-kit`, `wayland`,
  `x11`) and `gpui_util` at `=0.3.0`, and `gpui-component` and
  `gpui-base` at `=1.0.0` with their default feature, which since 1.0.0
  selects the official `gpui` (it is still named `gpui-pre`). GPUI is
  bumped only when gpui-component bumps, as under D2. Only `kyubi-ui`
  depends on gpui-component and gpui-base; feature crates use plain
  `gpui` through the workspace alias.
- **One GPUI.** `deny.toml` bans `gpui-pre`, `gpui-pre-platform`,
  `gpui-pre-util`, `gpui-fast`, `gpui-unofficial` and `gpui-ce`.
  `gpui-pre-macros` 0.3.16, which gpui-component and gpui-base 1.0.0
  still require for one derive (`derive_inspector_reflection`), is the
  one `gpui-pre` crate in the graph; it is a proc macro that expands to
  `gpui::` paths.
- **Windows shaders.** `gpui_renderer_d3d11` 0.3.0 compiles its HLSL
  with `fxc.exe` in its build script in every profile and embeds the
  result (`build.rs`, `compile_shaders`; `src/directx_renderer.rs`,
  `include_bytes!`), so a binary built with debug assertions no longer
  reads `shaders.hlsl` from the build machine's registry at run time.
  D86's profile overrides are removed; dev builds regain the DXGI debug
  layer where the machine has it, and fall back without it with a
  warning.
- **What moved in code.** `App::open_window` returns a task, so
  `kyubi_ui::open_main_window` returns one and the binary's start
  continues once it resolves (`window_opened`).
  `Window::is_action_available_in` takes `cx` and counts app-wide action
  handlers, so the automation endpoint dispatches an action aimed at a
  panel when either the panel's path or the app handles it.
- **Colour faces.** On Linux and macOS, 0.3.0 draws any face with a
  `COLR`, `CBDT` or `sbix` table in colour, bundled faces included
  (`gpui_renderer_wgpu`, `has_color_glyphs`; `gpui_platform_apple`,
  `has_color_glyphs`), which is the condition D133 waits on. Linux draws
  COLRv0 only (swash reads base-glyph records). Windows draws COLRv0 as
  before. COLRv1 is drawn nowhere. Read in the sources, not yet seen on
  screen.

Reason: Zed released GPUI from its own repository
(`zed-industries/gpui`, commit `531fd5d`) as `gpui` 0.3.0 on 2026-12-09,
owned by Zed staff and the `zed-industries` crates.io team and published
through trusted publishing (the platform crates were uploaded by hand by
a Zed team member); gpui-component 1.0.0 (2026-12-14) moved to it; and
`gpui-pre`, republished weekly until 0.3.16 on 2026-12-07, has had no
release since (read from crates.io on 2026-12-21). On 2026-12-21 the
root workspace type-checked and passed clippy with
`--all-targets --all-features` on Linux against it, and the tests of
`kyubi-ui`, `kyubi-automation` and the feature crates passed. The
release cadence of the new line is unknown: 0.3.0 is its only release,
and Zed itself now depends on `zed-industries/gpui` by git revision. If
the crates.io line falls behind what kyubi needs, a pinned git revision
is the fallback and needs its own record (Q4). gpui-component 1.1.0
(2026-12-21) passes the workspace's seven-day publish-age cooldown on
2026-12-28 and is then an ordinary bump.

### D138. A row's notes are icons before its time, and the time comes last (accepted)

The owner asked on 2026-12-21 that the time always come last in a row's
head, at its right edge, in the same column as every other row's time: a
row the key pool decrypted drew "Decrypted with keys from your account
…" after its time, so that row's time stood to the left of the others'.
The owner also asked that a row's notes become symbolic icons with
tooltips. This supersedes D125's order of the marks after the time; the
rest of D125, D126's placement and D135's shield stand.

- **The time comes last.** Every row kind a panel draws through the row
  frame (messages, undecryptable rows, rows the key pool hides, rows a
  module or the generic fallback draws, in timeline, thread and event
  panels) ends its head with the time, flush right, so every time ends
  in one column. The notes stand before it.
- **Notes are icons.** In the head's order: the SDK's shield (D135),
  edited (a pencil), pinned (a pin), the key pool's (a key, D46), and a
  local echo's send state (a clock while it is sent, a warning triangle
  when it was not). Each is an 11-pixel icon on the head's line, a
  `Status` node of its own (`.row.<k>.shield`, `.edited`, `.pinned`,
  `.badge`, `.send`), labelled with its kind in words that hold no
  identifier ("decrypted with another account's keys" for the key
  pool's). Its tooltip gives the note's whole text; the key pool's names
  the decrypting account by its drawn name, a user ID in the monospace
  face, escaped and with its escaped characters named (D123, D124,
  D130). The pencil, key and clock are new contributor-drawn icons in
  the set's style (`crates/kyubi-ui/assets/icons`, GPL-3.0-or-later, as
  their SPDX headers say).
- **Security notes keep their colour.** A red shield is drawn in the
  danger colour, as D135 has it, and the key pool's key in the warning
  colour, as the mockup's badge was, so a row another account decrypted
  is seen at a glance though its note is now an icon. Every other note
  is muted.
- **A named action says them.** `timeline::ShowRowNotes` (`g n` in the
  `kyubi` and vim-like presets, the palette in every preset, and
  `kyubi-ctl do`) puts the selected row's notes, in order, in the status
  line, naming the decrypting account by its label, as the accessibility
  tree reads it (D25).
- **Checked by geometry.** View tests read where each part was laid out:
  in nine row kinds, at a wide and a narrow width, the time ends the
  head and every time ends in one column, and each note stands before it
  on its line; each note kind is drawn as its icon, with its tooltip
  text; and neither the snapshot nor the status line holds the
  decrypting account's user ID.

Reason: the owner's request. A time that moves with the notes cannot be
read down a column, and text notes after it pushed it left by their
length. Icons keep the head one line in a narrow panel. The key's
warning colour stands in for the visibility the badge's words had, since
D46 makes acting on such a row ask first.

### D139. A message's `details` are collapsed until the reader opens them (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 that a message's `details` blocks be drawn
as they are in a browser: the sanitizer kept `details` and `summary`
(HS-1), but the timeline drew every block inside them, so a collapsed
log or answer showed in full.

- **Drawing.** A `details`' `summary` is a line of its own with a
  chevron before it, pointing right while the block is closed and down
  while it is open; the blocks inside the `details` are drawn only while
  it is open, and a nested `details` only while each one around it is. A
  `details` with no `summary` shows "Details" where it begins, as
  browsers do. A `details` starts closed: Matrix's attribute list (spec
  v1.20, `m.room.message` msgtypes, read 2026-12-21 at tag `v1.20` of
  `matrix-spec`) does not list `open`, so the sanitizer drops it and a
  sender cannot have one start open (**proposed**; keeping `open` would
  add it to HS-2 in the verified sanitizer).
- **Opening and closing.** A click on a summary opens or closes its
  `details`. `timeline::ToggleDetails` (`g d`, in the palette under
  `standard`) does the same with a block named by its place among the
  message's `details`; with none named, on the selected message, it
  opens every block when any is closed and closes every block when all
  are open. The timeline panel keeps which blocks are open, by row and
  place, and carries them when a row's key changes, as it does revealed
  spoilers. The summary line is a button with `aria-expanded` and the
  accessibility ID `kyubi.panel.timeline.<p>.row.<k>.details.<n>`, and
  the snapshot's row says `rich.details`, `open` or `closed` for each
  block (automation protocol 32).
- **Other panels.** Thread panels and the event panel, which draw rich
  text read only (D136), draw every `details` open with its chevron
  down, so nothing in them is out of reach while they take no click
  (**proposed**; superseded by D382 on 2026-12-22: they start closed
  there too and take the click). Copying a row, its label and its
  snapshot text keep the whole text, closed blocks included.
- **Where the rule lives.** Whether a row takes the toggle is decided in
  the shell, as `timeline::ToggleSpoilers`' is: its message's parsed
  body holds a `details`. Both choices belong in `kyubi-core` beside
  RN-14 and RN-15, whose shell call is still to be built; the
  [TODO.md](../TODO.md) item for the spoiler toggle covers this one too.

Reason: the owner's request, and the spec's own suggestion that clients
render the tags they allow. Drawing the open state from the panel, as
spoilers are, keeps the cache of parsed bodies shared between panels and
free of what a reader did.

### D140. No colour by an account's place: an account is in its identity colour or neutral (accepted)

The owner decided on 2026-12-21 that nothing takes a colour from an
account's place in the list. An account's colour is either on, the
identity colour of its user ID (D116, UC-7), or off, a neutral colour.

- **Colour by order is gone.** The theme tokens `account_1` …
  `account_8`, the account-scope setting `accounts.marker_color` (`auto`
  by the account's place, or a palette name), and the core's `auto`
  marker colour (component 22's MK-1 to MK-3, `kyubi-core::markers`) are
  removed. [Q191](open-questions.md#for-the-user), which asked how that
  colour follows a removal, has nothing left to answer. The marker's
  tag, `accounts.marker_tag`, stays.
- **On or off, per element.** An element that names an account is in the
  account's identity colour where its switch in
  `appearance.identity_colours` is on and the user ID is known, and
  neutral otherwise: a fallback avatar a plain raised tile under muted
  ink, a mark, swatch or bar the theme's muted text colour. This accepts
  D127's reading for a switch that is off. Every element that took the
  marker's colour gets a switch in D116's pattern, on by default: an
  account's avatar on a tab (`tab_account_avatar`), in the status bar
  (`status_bar_avatar`), in the account manager
  (`account_manager_avatar`), in the navigator's "On screen" list
  (`on_screen_avatar`) and in the verification panel
  (`verification_avatar`), and the swatch beside an account's tag or ID
  in lists and headers (`account_marker`). A room's title bar keeps its
  accent bar in the room's colour (D116); with that switch off the bar
  is neutral, where it was the account's marker colour (D38).
- **The theme's contrast checks** (component 37, BC-1 to BC-5) no longer
  name account colours: the indicators checked at 3:1 on each surface
  are the focus ring, the border and the accent.
- **Themes.** The built-in themes and the documented token list lose
  `account_1` … `account_8`. No theme file is loaded yet; once a loader
  exists, a file that still sets them gets the reader's `unknown-key`
  warning and loads. A settings file that still sets
  `accounts.marker_color` gets that warning today.
- **Superseded.** The rule of D106 and of
  [ui-and-keyboard.md](ui-and-keyboard.md#hashed-colours) that keeps
  `hashed_colors` apart from the account colours, the colour of
  [accounts-and-crypto.md](accounts-and-crypto.md#account-markers)'s
  account markers, and D38's account colour on a title bar.

Reason: the owner's choice. A colour by place changes when accounts are
reordered or removed, and it disagreed with the user ID's colour that
the same account takes elsewhere (bug B87); one colour per account, from
its ID, or none, cannot disagree with itself.

### D141. The focused panel's frame one quiet solid pixel (accepted)

The owner did not like D128's dashed frame and decided on 2026-12-21
that it is solid and quiet instead. D128 is accepted, so its dashed part
is superseded here; its space rail dots stand.

- **Solid, one pixel.** The focused group's frame in a split centre is
  `border_1` as before, one device pixel at scale 1 and scaled with the
  display, in GPUI's default solid style. It is still a full frame on
  the group's own edge, and the core's rule for when it shows (UC-12)
  stands.
- **Quiet colour.** The colour D117 gives it, the shown room's by
  default and the accent or neutral as `appearance.focus_border` says
  (neutral is now the theme's `text`, where it was `text` at 72% over
  the background), is mixed 40% into the theme's ordinary `border`: each
  channel is 0.6 of the border's and 0.4 of the frame colour's, opaque.
  The mix is `kyubi-ui`'s `identity::quiet_frame`, GPUI's own
  source-over `Hsla::blend` at a fixed weight. It chooses nothing, so it
  is drawing (D15's rendering class) and stays out of the core; which
  colour is mixed remains the core's decision (UC-12, D117, D120).
- **Lower contrast, on purpose.** The frame no longer reaches the 3:1
  that ui-and-keyboard.md's focus-visible styling asked of it (WCAG 2.2
  SC 1.4.11); that requirement is superseded for the frame. The theme
  validator never checked the frame, which is a mix and not a token.
- **The mockup** draws it the same way, with CSS `color-mix` at 40% into
  `--border`. The navigator's target beacon stays dashed, 1.5 px, 3 px
  inside the panel and in the `focus_ring` colour, so the two now differ
  by line style as well as by width, place and colour.

Reason: the owner's choice. Even dashed, the frame was a strong line
around half the window; a quiet solid edge still says which group has
focus, at a glance, without drawing the eye.

### D142. GitHub frees the landing lock (accepted)

The owner approved it on 2026-12-21, after landings from cloud sessions
had left `ci/landing` behind again and again. It amends D93, where
`just land` alone deleted the lock: a cloud session's git proxy lets it
push a branch but not delete one, so each such landing blocked the next
until someone deleted the branch from another machine.

- **A workflow deletes it.** `landing-lock.yml` runs on each push to
  master and whenever a workflow run on `ci/landing` ends. It deletes
  `ci/landing` if its commit is on master or CI failed on it, and
  otherwise leaves it. `just land` still deletes the lock itself where
  it may, which is sooner after a failure.
- **One judgement.** The workflow runs `scripts/land.py --free`, which
  reads CI's runs with the function `just land` waits with, so a trial
  job's failure frees nothing and the newest run of a commit counts.
- **The commit being landed never gets the token.** The job's token can
  write to the repository, so the workflow and the script are read from
  master, not from `ci/landing`, and the delete names the commit it
  expects there.
- **A lock left behind is moved, not deleted.** The next `just land`
  takes it over by pushing its own commit over it, which needs no right
  to delete. It does so at once when the lock's commit is on master,
  whether or not the workflow has run. A thread that died after CI
  passed leaves a lock nobody can tell from a landing still under way;
  that one is taken over after 30 minutes, as before.
- **A landing that was cut off can go on.** The commit `just land` makes
  is the same whenever HEAD, the message and master are, and pushing a
  commit to a lock already at it succeeds. So running the same command
  again waits for the CI run it has and finishes. This was so before,
  but written down nowhere: on 2026-12-21 a cloud machine's restart cut
  off a landing that had passed, and its agent took it for lost.

Freeing the lock early could not harm master: `just land` checks that it
still holds the lock before it pushes, and master takes only
fast-forwards.

Reason: the lock belongs to GitHub's side of the landing, which every
machine shares. Freeing it there depends on no machine's rights and
nobody's attention.

### D143. Raster images are drawn one pixel to one device pixel, resized on the CPU (accepted)

On 2026-12-21 the owner compared kyubi's space rail with Sable's, a
browser-based client, and found kyubi's avatars jagged at their edges
and outlines, and asked that every image and avatar drawn through
`img()` be fixed, not only the rail's (B92).

The cause is GPUI's drawing of an image, not kyubi's. GPUI 0.3.0 uploads
an image to its sprite atlas at its own size, with one mip level
(`MipLevels: 1` in `gpui_renderer_d3d11`'s `directx_atlas.rs`,
`mip_level_count: 1` in `gpui_renderer_wgpu`'s `wgpu_atlas.rs`, read
2026-12-21), and its fragment shader samples it once per screen pixel
with a bilinear sampler. Kyubi's avatars are 96-pixel PNGs drawn at 13
to 28 design pixels; at 100 % scale each screen pixel then reads 4 of
the 9 to 49 pixels under it, and thin lines and edges break into stairs.
A browser shrinks with every source pixel counted.

- **One pixel to one device pixel.** A raster image `kyubi-ui` draws is
  a `Picture` painted on a canvas: at paint time it counts the device
  pixels its bounds cover, with each edge rounded as GPUI rounds it
  (`device_px::device_span`, EX-1), and hands `Window::paint_image` a
  picture of exactly that many pixels, so GPUI samples each once.
  Avatars of people, rooms, spaces and accounts, and a module's
  `media_thumbnail`, are drawn so; SVG icons and glyphs are not, since
  GPUI rasterizes them at their device size already.
- **Resized by `kyubi-media`, in premultiplied alpha.**
  `kyubi_media::sized::cover` resizes with a Catmull-Rom cubic, which
  counts every pixel under a screen pixel, is sharper than a tent and
  rings less than Lanczos at a hard edge, and cuts to the target as
  `object-fit: cover` does. Colours are weighed by their alpha first, so
  a transparent pixel's black does not fringe an edge; `avatar_png`'s
  shrink to 96 pixels does the same (with Lanczos, as before).
- **Made once per size.** A picture keeps the last four sizes it was
  drawn at; GPUI's atlas drops the textures of those released.
- **Thumbnails decoded by kyubi.** A module's thumbnail is decoded by
  `kyubi_media::sized::picture` (the decoder its sniffed type names,
  under an avatar's limits, first frame only) on GPUI's background
  executor once it is first painted, kept at most 720 pixels on its
  shorter side, and drawn at its own size in logical pixels shrunk to
  fit 240 by 240, as `img()` drew it before. GPUI's own decoder no
  longer reads a module's bytes.

Reason: the owner's request, and the cause above. Resizing on the CPU
needs no change to GPUI: mipmaps in GPUI's atlas would fix every image
for every GPUI app, but would need a `[patch.crates-io]` of three GPUI
crates until upstream takes it. An avatar's resize is of a 96-pixel
picture, once per size, on the main thread; a thumbnail's larger decode
is off it.

### D145. A setting may be set as narrowly as it can take effect; profiles hold the settings (accepted; the scope of each setting and the timing rule proposed)

The owner asked on 2026-12-21 that a profile hold the application's
settings, with only rare exceptions above it, and that most settings
also be settable for an account or a room. On the same day the owner
chose to keep a shared layer beneath the profiles
([Q421](open-questions.md#for-the-user)).

- **The rule.** A setting's max scope is the narrowest place where a
  different value could take effect. `application` is only for what the
  process has one of (its log, its Tor helper, its state key, an
  external program) or what must hold across profiles.
- **"All profiles".** The application scope keeps its place beneath the
  profile and is shown as "All profiles". Edits go to the window's
  profile unless the user chooses otherwise. A setting that can only be
  shared is never a refused row: it says that it applies to all
  profiles, and editing it writes the application file.
- **The settings** (**proposed**). Of the 48 settings that
  `kyubi-settings` registered as application-only, 42 are raised, one
  (`keymap.preset`) waits for scoped keymaps, and five stay:
  `log.filter`, `network.tor.detect_environment`,
  `privacy.attachments.ffmpeg_path`,
  `privacy.timing.startup_delay_max_secs` and `window.default_profile`.
  The list is in
  [plans/settings-scopes.md](plans/settings-scopes.md#registered-settings-that-are-application-only-today).
  Every reader resolves with the profile of its window or account.
- **Security settings** (**proposed**). `network.require_tor` stays
  `tighten-only`, so a profile can add the requirement and never remove
  it. A setting raised to `room` that affects what leaves the machine
  gets a safety order first, unless neither end is the safer one:
  `privacy.attachments.max_dimension` and `.jpeg_quality` scale a
  picture the user chose to send and leave none of its metadata in, so
  they have none. No network setting goes below `account`.
- **Between profiles** (**proposed**). A shared edit that acts on
  accounts, such as publishing presence, reaches the active window's
  profile at once and each other active profile after a delay of its own
  from the core's schedule, so that one edit does not link them.

Reason: the owner's model of a profile. The earlier scopes followed what
had a single reader at the time, not what could differ. The shared layer
stays because profiles exist to keep accounts apart, so sharing a value
between them should be a deliberate step.

### D146. A room's own settings are sealed; presets group rooms (accepted; the choices listed as proposed are proposed)

The owner did not want room and account IDs in the configuration files,
and wanted changing one room from its right-click menu to stay simple.
On 2026-12-21 the owner chose sealed values for each room, with presets
added later ([Q420](open-questions.md#for-the-user)). An account's
directory is already named by a random `acct-id`, so only the room and
space tables change.

- **Sealed.** The values of one room or space, and the pins and presets
  that name one, are state kyubi writes. They are sealed (D32) in a file
  of the account under `<data>`, and no configuration file kyubi writes
  holds a room or space ID. **Proposed**: the file is
  `<data>/accounts/<acct-id>/rooms.enc`, under the account's store key,
  padded to a multiple of 4 KiB.
- **Through the app.** Changing one room never requires naming or
  creating anything. The interface addresses rooms by `RoomKey`, and the
  account actor supplies the ID for a write as it does for a read (D54).
- **Presets, later.** A preset is a named group of settings of max scope
  `room` in the application's or a profile's file. Its name and content
  are plain text; which rooms use it is sealed. **Proposed**: a room's
  presets apply after its space chain and before its own values.
- **An unreadable file** (**proposed**). The account's rooms take the
  safe end of every security-ordered setting of max scope `room` until
  the user discards or replaces the file, since the lost values may have
  been the stricter ones.
- **Old tables** (**proposed**). `rooms` and `spaces` tables in an
  account's settings file keep applying, with a warning and an action
  that moves them into the sealed file.

Built 2026-12-22, but for presets and the move of old tables
([configuration.md](configuration.md#sealed-room-settings)). Two choices
made while building it are **proposed**. A file that does not open stays
in its place, so that every start finds it and the safest values hold,
until the user discards it; setting it aside at once would loosen the
rooms silently at the next start. And where an old table and the sealed
file both hold a room, the sealed values are set over the old ones key
by key; where one of the two is lost, the room takes the safest values.

This supersedes the part of D32 that leaves the room IDs of an account's
room tables readable, and narrows D9 and R7: room and space values are
edited in the app, not in the files
([Q422](open-questions.md#for-the-user), answered by D622, asked what
text editing remains).
[plans/settings-scopes.md](plans/settings-scopes.md) has the options and
the work.

Reason: the owner's choice. One room and a group of rooms are separate
jobs: a sealed value keeps the first simple, and a preset does the
second without a generated group for every customised room.

### D147. What cannot be read of a settings layer counts as its safest value (accepted)

Until 2026-12-22 a settings file that did not parse at the start left
its scope empty, and a key whose value had the wrong type was dropped,
so the broader layers showed through. A `network.require_tor` or a
`privacy.screen_capture.exclude` in it was then silently not in force
([Q390](open-questions.md#for-the-user), part a). This record follows
the recommendation made there and extends it to every security-ordered
setting, which D146 needs for a room's sealed values.

- **The rule.** Where a layer, or one key of it, cannot be read, the
  layer holds the safest value of each security-ordered setting it may
  set and that could not be read. It takes part in the resolution as any
  other layer does: a narrower layer that was read still overrides it
  where the setting's merge kind lets it, and policy still wins. The
  result is never less safe than it would have been had the layer been
  read, whatever it held.
- **What counts as unreadable**: a file that does not parse or is not
  text, a link in the file's or its directory's place whose target is
  gone, a scope with two files, a table, condition block or key that is
  given twice or has the wrong type, and the profiles an `extends` chain
  names and cannot reach (a missing base, a ninth profile, an `extends`
  that is no name). A file that does not exist is empty, not unreadable,
  and a key that no setting has, or that its layer may not set, was
  never in force.
- **While kyubi runs**, a file that stops parsing keeps the values of
  its last good read, as before, so a half-saved file changes nothing.
- **Said, not silent.** `inspect` names the layer as one that could not
  be read, and the settings editor shows it.
- **Which value is safest** is decided in the core, from the setting's
  safety order. A setting without an order keeps the old behaviour.
  `privacy.screen_capture.exclude` and `network.direct.ipv4_only` had
  none and now have the safe value `true`, so an account whose file is
  lost connects over IPv4 only until the file is repaired.

The price is that a typing slip in the application's file keeps every
`direct` account offline at the next start, until the file is repaired,
because the file may have required Tor.

Reason: the lost value may have been the strict one, and only the user
can say. Failing towards the safe value is what D6 does for Tor and what
the screen-capture rule already did for a failed read.

The owner accepted it on 2026-12-23, with that price
([Q390](open-questions.md#for-the-user), part a, and
[Q425](open-questions.md#for-the-user)).

### D150. The settings editor scrolls, searches and gives each setting a widget of its type (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 for an editor closer to VS Code's that
stays easy to drive from the keyboard: the first form did not scroll, so
the settings past the panel's edge could not be reached (B100), and it
showed keys and JSON where a reader wants titles, descriptions and
controls. Which scopes a setting may be set in is a separate plan and
does not change here.

- **Layout** (**proposed**). A search field, the scope tabs, then the
  settings in one scrolling list under a heading for each section, with
  the sections listed at the left where the panel has room. A setting
  shows its title, its description, its widget, its key and its notes.
  The selected setting is always scrolled into view.
- **Search.** The query is split at white space into words (the shell
  turns every Unicode white space into a space, EX-3), and a setting is
  listed exactly when every word finds it. A word that starts with `@`
  is a filter: it finds a setting that has a tag beginning with the
  word. Any other word finds a setting whose text holds it: its section,
  title, description, key and extra search words, case-folded. The
  settings listed keep the order they have without a query, so a section
  never moves. The tags are `@modified` (the edited scope's file sets
  it), `@tag:<tag>`, `@id:<key>`, `@scope:<scope>` for each scope that
  may hold it, and `@feature:<module>`. Matching the beginning of a tag
  lets a filter work while it is typed (**proposed**). Decided in the
  core ([verification.md](verification.md#55-settings-search)).
- **Widgets by type.** The value type's own schema picks the widget: a
  checkbox for a boolean, a drop-down list with each choice's
  description for an enum, a text field for text, a bounded number, a
  list of words and, as JSON, a map. Nothing is written by hand for a
  setting. A choice and a checkbox write at once; a text field writes on
  `enter`.
- **No setting is refused for its scope.** The scope tabs read "All
  profiles" for the application's file, "Profile: " with the profile's
  name, and the account, and an editor opens on the profile. A setting
  the edited file may not hold is edited in the nearest scope that may
  hold it, broader ones first and then narrower, from whichever tab is
  open, and says whom the change applies to ("Applies to all profiles").
  A set is written there. A reset removes the setting from the edited
  file where that file sets it, so that a stray value can be cleared,
  and otherwise from the file a set would go to; it never touches a
  third file. The modified bar and `@modified` follow the same file as
  the reset. Which scope that is is decided in the core. A scope that
  may hold only the empty set counts as one that may hold the setting,
  and the store refuses a value that does not fit. Only policy makes a
  row read-only.
- **Every mouse affordance is an action** (D25). `settings_editor::Set`
  writes a value named by its text, which is what a click on a checkbox
  or a choice dispatches and what automation uses.
- **A settings button** stands in the window bar beside the docks'
  buttons, where it is in reach whether or not the navigator is shown
  (**proposed**; the owner named the space rail's foot as the
  alternative).

Reason: the owner's request. Taking the widget from the schema keeps
[configuration.md](configuration.md#the-settings-ui)'s rule that no
hand-written table of settings exists, so a new setting gets its control
without a change to the editor.

### D155. The log viewer is a sortable table of the owner's values in the clear, with a redacted and an unredacted copy (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 for the log viewer to be a detailed list,
a table whose columns sort; for it to show records unredacted, since the
log is the user's own data and redaction exists to keep it from others;
for copies as JSON Lines both with and without redactions; and for a
dock tall enough to read. This supersedes D108's "Outline first, values
by name" and its "Copies are outline JSON Lines", and, for the memory of
the running process alone, D22's and D33's rule that no value is stored
before redaction. The rest of D108 stands: the bottom dock, the session
filter, and a query that reads no value.

- **The table.** One row a record, in six columns: time, level, account,
  event, source (the target) and details (the event's message, then its
  other fields and its spans' as `name=value`). The account is the
  account's user ID as the window knows it, or its `acct-id` tag for an
  account that is gone. A press on a column's header sorts by it, and a
  second press reverses it. `log::SortBy`, `log::SortNextColumn` (`s`)
  and `log::ReverseSort` (`shift-s`) do the same from the keyboard. The
  order is decided in the core (component 58 of
  [verification.md](verification.md)). Time sorts by the order recorded,
  so a clock set back does not shuffle the rows (**proposed**). Sorting
  by another column stops following the newest record (**proposed**).
- **Both forms are kept.** The logging layer redacts every string value
  as before and keeps beside it, in the ring and in the open spans whose
  fields it reads, the text it was given where the two differ. The
  redacted form is what every reader gets by default: `kyubi-ctl logs`,
  the `Debug` form, the snapshot, and a log file once
  `privacy.logs.to_file` is built. The clear form has a name of its own,
  and only the log view reads it. It is wiped when its record leaves the
  ring, and it is cut at the redactor's length limit.
- **As drawn.** A value the redactor hides something of holds an
  identifier, so all of it is drawn with each character outside
  printable ASCII escaped (D124, D130): a look-alike letter or a
  bidirectional control in an ID from another server shows as what it
  is, at the price of the other words of that value. Any other value
  keeps its letters. A control character is escaped in the fields under
  the table and is a space in a row (**proposed**).
- **What stays hidden.** A value in which the redactor finds a
  credential (an `Authorization` value or an `access_token=`) keeps no
  clear form, so the view shows it redacted: nobody reads a log for a
  token, and one copied into a bug report gives the account away
  (**proposed**). The fields D78 drops are still dropped.
- **Copies.** `log::CopySelected` (`y`) copies the selected records
  whole, as shown. `log::CopySelectedRedacted` (`shift-y`) copies the
  same records with every value redacted. Both write the log file's line
  shape, one object a record, not the outline. `log::SelectAll` selects
  every record the filter keeps and replaces `log::CopyShown`. The
  unredacted copy is marked as a secret and refused where it cannot be
  marked, as D108 has it. The redacted copy is a plain one, since it is
  made to be handed on (**proposed**). The status line says which of the
  two was made.
- **Nothing to reveal.** `log::RevealField` and `log::HideValues` are
  gone. Accessible labels and snapshots still hold names and types and
  never a value (D25), so a clear value is drawn and nowhere else.
- **Its height.** `workspace::OpenLog` gives the bottom dock 16 lines
  when the dock has the least size, 4 lines, which it has until someone
  sizes it. The layout does not record who sized a dock, so one the user
  made that small grows too; any other size is left alone.
- **What an agent can still learn.** In a session that is not a fixture
  one, the endpoint carries no value, but a `do` can make the unredacted
  copy, and the snapshot's rows stand in the order of the values when
  the table is sorted by them ([Q440](open-questions.md#for-the-user)).

Agents still read logs by outline (D22): this record changes what the
user sees in their own window and what they choose to copy, not what an
agent may read unasked.

Reason: the owner's request. The tags hid from the user what the rooms
beside the log already show, and made the log useless for telling which
room or server a failure was about. Keeping the redacted form as the
default one means a new reader of the ring cannot leak by omission.

### D156. Automation copies nothing from real accounts (accepted)

The owner decided on 2026-12-22 ([Q440](open-questions.md#for-the-user))
that an agent driving a development build must not be able to copy the
log or messages out of real accounts. The endpoint shows none of that
text, but the clipboard is one an agent can read. This amends D155's
"What an agent can still learn".

It is a second lock. The start gate already keeps the endpoint off every
root that holds an account outside the harness (AG-1, AG-2), and an
account outside it cannot be added there. As with each reveal, the copy
asks again, so a fault in the gate does not by itself give anything
away.

- **The rule.** Input sent through the endpoint (`do`, `keys`, `type`)
  copies only where the core would let the endpoint show a snapshot's
  text in clear (`may_reveal`, AG-5): in a fixture session. Elsewhere
  each copy is refused with "automation may not copy from real
  accounts", and `do` answers `Refused`.
- **Which copies.** All of them: the log's, redacted or not, a message's
  text and source, a permalink, a link, the recovery key, and a text
  field's copy and cut, since a field can hold a message being edited.
  One rule at the clipboard needs no list of actions to keep up to date.
- **Whose input.** The refusal lasts for the request, a few
  milliseconds. A key sequence still waiting for its next key when the
  request ends is dropped, so that nothing of it runs later. The user's
  own copies at any other time are made as before.
- **Which accounts.** Those the window holds and those removed from it
  since it opened, because the log still holds their records. The same
  now goes for every other reveal of the endpoint. The question is asked
  as for a snapshot's text; the conditions are the same for every kind
  (AG-8).
- **What it does not cover.** The operating system's accessibility tree
  could press a copy button, but `kyubi-ctl a11y` reads and presses only
  in a fixture session. An agent with a shell can use any other tool of
  the user's to press keys in the window; this rule is about kyubi's own
  endpoint. The snapshot's rows still stand in the order the table is
  sorted by, which tells little.

### D157. The log's rows are chosen as files in a file list are (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that a click with `ctrl` (`cmd` on macOS)
add or remove one row of the log viewer, beside the click with `shift`
that D155 has, so that records that do not stand together can be copied
at once. This amends what D155 says of a range under another order.

- **The clicks.** A click chooses its row alone. With `ctrl` it adds the
  row to the chosen ones, or takes it off, and changes no other row.
  With `shift` it chooses the rows from the one the cursor is on, which
  is the one clicked last or the one the keys moved to, to this one in
  place of all others; a second click with `shift` draws that range anew
  from the same start. With `ctrl` and `shift` the range is chosen
  beside the rows chosen already. This is what the file lists of Windows
  and most of Linux do; the Finder adds the range without `ctrl` as well
  (**proposed**).
- **The keys**, as in the member list (D473). `x` (`log::Mark`) marks
  the selected row, and once something is marked the arrows, `j` and `k`
  move without changing what is chosen; `x` then adds the row they are
  on or takes it off. `v` opens a range beside the marked rows, a second
  `v` drops it, and `x` keeps it. `u` (`log::ClearMarks`) goes back to
  the one row the keys are on (**proposed**).
- **What a copy takes**: the chosen rows, in the table's order. With
  none chosen, which a click with `ctrl` on the only one gives, it is
  refused.
- **Under a new listing** the chosen records stay chosen, whatever the
  table is sorted by, and no record joins them by itself. One the filter
  or the ring drops is no longer chosen, so nothing is copied that the
  table does not list. A range whose start is dropped, or whose table is
  sorted anew, ends with its rows chosen as marked ones. (D155 kept the
  range's last row alone.) Where the row the keys are on is dropped,
  they go on from the first chosen row left, so a screen reader always
  has a row to say while any is chosen.
- **Following.** The newest record is followed only while it is the one
  row chosen by itself.

The decision is the core's (`kyubi-core::log_select`, component 59 of
[verification.md](verification.md)).

Reason: the owner's request, and the habit every file list has taught.

### D160. A dock is not closed or split as the centre's groups are (accepted; the choices listed as proposed are proposed)

The owner reported on 2026-12-21 that the navigator's sidebar and the
bottom dock are special but are still treated as the centre's tab groups
are, and that the close key closing them is surprising. D94 had made
that true of the navigator only in part: closing it hid its dock. This
narrows D17 and D94 for the keys that act on "the focused group".

- **What a dock refuses.** While focus is in a dock, closing the focused
  tab, its group, the group's other tabs or the region's other groups,
  splitting, splitting out and collapsing do nothing but say so in the
  status line, which names the dock and the key that hides it. The close
  key in the navigator therefore no longer hides it.
- **What stays.** Showing, hiding, auto-hiding, resizing and focusing a
  dock, switching between its tabs, zooming, and moving panels into a
  dock and out of one work as before, within what D94 leaves the
  navigator.
- **Closing a dock's panel names the panel** (**proposed**).
  `panel::Close { panel }` closes the panel it names wherever it is: the
  context menu of a tab offers it and a middle click on a tab does it.
  On the navigator it still hides the dock (D94), so there is always one
  navigator.
- **A dock looks like one** (**proposed**). Its tabs carry no X. Its tab
  bar ends in a button that hides the dock.
- **Where the rule lives.** `kyubi-core::layout` answers whether an edit
  meant for the centre's groups may run on a group
  ([component 61](verification.md#61-docks-and-the-centres-edits)); the
  shell asks before it runs one. The layout's own rules and proofs do
  not change, as with D94.

Reason: the owner's report. A dock is furniture that is shown and
hidden, and what the user opens and closes all day is in the centre, so
one key press too many must not take a dock's view away.

### D161. Context menus, and dividers the mouse drags (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21, and for the menus on 2026-12-18, for
menus on a right click and for groups and docks that the mouse resizes.

- **One menu, many subjects.** A right click on a message, a room, a
  space's tab, an account, a panel's tab, a member or a dock opens a
  menu of the actions that exist for it, with their keys. `shift-f10`
  and the menu key open it for what is selected (D25), at the selected
  row. `context_menu::Open { on, at }` names the subject by the interned
  keys the other actions use, so `kyubi-ctl do` opens it too.
- **A menu runs actions and holds no rule.** An entry dispatches a named
  action that a key or the palette also reaches. Before it does, the
  menu selects its subject again by key, and says so and does nothing
  when the subject is gone: a sync may have moved or removed the row
  while the menu was open. A feature module's action is listed only
  where the palette would list it.
- **Settings for one room** are to be reached from the room's menu. How
  settings are scoped is being designed apart, so the menu has the place
  and no entry yet.
- **Dragging resizes as it goes** (**proposed**). Each move of the
  pointer makes one core `resize` or `resize_dock` edit, so the user
  sees the result, and the core clamps it. It replaces the plan of one
  edit when the drag ends. Consecutive resizes of one split are already
  one step of undo (LT-36), and a dock's size is no part of undo. The
  part that takes the pointer is wider than the line that is drawn, and
  belongs to the pointer only: the `Splitter` keeps the role, the label
  and the keyboard path. The pixel arithmetic is EX-1.

Reason: the owner's request, and D25's rule that a mouse affordance and
a named action ship together.

### D180. The composer's draft is Markdown, sent as `formatted_body` and coloured as it is typed (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 that the composer take Markdown, with
spoilers and small text as chat clients write them, that it produce a
`formatted_body`, and, if it can be done well, that it highlight the
Markdown while it is typed. The composer had sent every draft as plain
text, though [ui-and-keyboard.md](ui-and-keyboard.md#the-composer) had
planned the Markdown since the first design.

- **What is read.** CommonMark with GitHub's strikethrough, tables and
  bare links, and three forms from chat clients: `||spoiler||`, a line
  that starts with `-#` for small text, and `__underline__`, which is
  bold in CommonMark and underline in Discord (**proposed**). HTML that
  is typed is text. An image is sent as a link to its address, since a
  message may only show media on the homeserver. A line break in the
  draft breaks the line in the message.
- **Where chat and CommonMark differ** (**proposed**). A quotation ends
  with its `>` lines, so an answer typed on the next line stands under
  the quotation; CommonMark would take it in. A code block also closes
  on backticks at the end of its last line, and the words after its
  opening backticks are its first line unless they name a language. A
  line underlined with `---` or `===` is no heading, and nothing defines
  a link by reference. An address ends before two bars, so
  `||https://example.org||` is a spoiler. What stands in angle brackets
  is an address only when kyubi would open it: `Option<io::Error>` keeps
  its brackets. Where the parser needs a character put in to read a
  draft so, the place comes from its own tree, not from a second reading
  of the text.
- **What is sent.** `kyubi_matrix::markdown` parses the draft with
  `comrak`, writes its tree as the token list the sanitizer reads, and
  writes `formatted_body` from nothing but what the verified
  `kyubi_core::rich_text::sanitize` keeps (HS-1 to HS-8). So a message
  kyubi sends stays within the elements, link schemes, nesting and
  length it would show if it received it. A link whose target the
  sanitizer drops goes out as text, target included. A draft the
  Markdown changes nothing of goes out with `body` alone.
- **`body`.** The draft as it was typed, as other clients send it. With
  a spoiler, the message's text without its markup and with `[Spoiler]`
  for each hidden stretch (**proposed**): a client or a notification
  that shows `body` must not show what the sender hid. MSC2010
  recommends a placeholder there too, with a link to the hidden text as
  an uploaded file, which kyubi leaves out: it would upload the text a
  second time, as media, to say what `formatted_body` already says.
- **Long messages.** `body` and `formatted_body` together stay within 44
  KiB as JSON writes them, which leaves room for the event around them
  under the 64 KiB limit once encryption has grown it by a third, and
  within the 4,096 spans the sanitizer keeps of a received message
  (HS-5). A draft past either goes out as typed and takes no colours;
  one with a spoiler is refused, with the draft kept, since sending it
  as typed would show what it hides (**proposed**).
- **The setting.** `composer.markdown` (room scope, on by default) turns
  the reading and the colours off for a room. The actor reads it for the
  room at each send, beside `composer.confirm_send`, and sends nothing
  when it cannot: neither end of the setting is safe to assume, since
  one shows what a spoiler hides and the other formats what was meant
  literally. Messages, replies and thread replies go through it;
  captions do not yet ([TODO.md](../TODO.md)).
- **Colours.** Both composers colour the draft from the same parse that
  sends it (`markdown::marks`), so a stretch that looks formatted is
  sent formatted: markup and small text muted, bold, italic, underline
  and strikethrough as they read, code on the code background, links in
  the link colour, and a spoiler on the background a revealed one has.
  What is typed keeps its place and its face, since the input draws one
  font. A slash command takes no colours. In a room whose setting is not
  resolved yet nothing is coloured, as a module's flag is off there
  (GT-8).
- **Where the rules live.** Reading the draft and writing HTML are the
  libraries' side of the shell (EX-3, EX-5); which elements and links
  may be sent is the core's. Three decisions over plain data are still
  in the shell and belong in the core (D15): whether a draft goes out as
  typed, formatted or not at all; the `body` written around a spoiler;
  and what an unread `composer.markdown` does. [TODO.md](../TODO.md) has
  the item. The crate is `comrak`, not the `pulldown-cmark` that
  [implementation/rust.md](implementation/rust.md) had proposed through
  matrix-sdk's `markdown` feature: `comrak` reads all three chat forms
  itself and gives each node's place in the source, which the colours
  need. Its crates and build script are recorded in
  [dependencies.md](dependencies.md).

Known limits: a spoiler does not reach across an empty line, and its
bars are then sent as typed, which the missing colour shows; there is no
way to give a spoiler's reason; and which HTML a client writes for a
given text differs between clients, so a formatted message can hint at
which client sent it (D23 hides the name, not the habits).

Reason: the owner's request. Passing the message through the sanitizer
that reads it back costs one more pass over a short text and leaves no
second allowlist to keep in step.

### D195. Opus reviews risky changes to unverified code (accepted)

The owner chose it on 2026-12-22. It supersedes the model D90 names; the
rest of D90 stands: which changes are reviewed, once, before they land,
and how each finding is answered.

- **Model.** The `shell-reviewer` runs on Opus 5.6 at `high`. The effort
  is set in the agent's definition, not left to the model's default.
- **Without Opus.** When Opus cannot be used, the owner is asked before
  another model reviews.
- **Not the auditor.** The `verus-auditor` keeps the model D89 names.

Reason: Opus 5.6 leads Fable 5.2 on the coding benchmarks of Anthropic's
own comparison (FrontierCode 2.0, 57.6% to 50.2%; Terminal-Bench 4.1,
73% to 68%;
[reported](https://officechai.com/ai/claude-opus-5-6-benchmarks-sonnet-5-6-benchmarks/),
read 2026-12-22) and costs half as much for each token
([models](https://platform.claude.com/docs/en/models/overview), read
2026-12-22). The two were not compared on kyubi's own shell reviews. The
author of a change is now often Opus too, so the reviewer is always a
separate agent that did not write it, as D90 has it.

### D175. The navigator's rooms are sorted, and its rows drawn, as the user chooses (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 for a toggle between ways to sort the
navigator's rooms, naming alphabetic, recent and space order, and
between ways to list them, naming one with a larger picture and the
room's latest message, cut to fit, under its name.

- **Two settings.** `navigator.sort` is `recent` (the default, and what
  was built: the order the SDK's room list gives, by latest activity),
  `name` or `space-order`. `navigator.rows` is `compact` (the default)
  or `preview`. Both can be set for the application, a profile and an
  account, and the navigator reads them for the account it browses.
- **Two buttons and their actions.** The tree's head has a button that
  goes on to the next order (`navigator::NextSort`, `space n s`) and one
  that changes the rows (`navigator::ToggleRows`, `space n v`).
  `navigator::SetSort {sort}` and `SetRows {rows}` name one. The
  selected room stays selected. Each writes the setting where it is set
  now, in the account's file or the profile's, and in the profile's file
  when neither sets it (**proposed**, with
  [Q461](open-questions.md#for-the-user)). Where something else still
  decides the setting after the write (a policy, the command line, a
  condition), the status line says so.
- **What each order means.** Under every order plain rooms stand before
  subspaces, as RT-3 has it, and rooms the order does not tell apart
  keep the recent order. `name` compares names folded as the filter
  folds them (EX-3). `space-order` puts a space's rooms in the order the
  Matrix spec gives a space's children (`order`, then the child event's
  time, then the room ID; ruma's `SpaceChildOrd`), for each space on its
  own, so a room in two spaces stands at its place in each. A tab that
  is no space has no such order and keeps the recent one. A child the
  space has no `m.space.child` event for, known only by its own
  `m.space.parent`, stands after the others, by room ID. A subspace has
  one place in the tree (RT-2) and is ordered by the list of the space
  it stands under there; a space with no row in the tree never orders
  another's rooms.
- **The filter** ranks by match under every order, as before.
- **The latest message** is the SDK's `latest_event`, read from the
  account's own store. The SDK works it out for every room a sync names,
  whether or not a row shows it, and keeps it with the room; showing it
  asks no server anything (matrix-sdk 0.20.1's
  `subscribe_to_room_latest_events`; its automatic back-pagination,
  which would, is off). A message the account cannot decrypt is no
  candidate, so the line then shows the one before it. The line shows a
  message's text on one line, "Message with a spoiler" in place of one
  that holds one, and names what has no text; the account's own messages
  begin with "You:". Another sender's name is not shown yet (TODO.md).
  The text is message content: it is in no log, and the snapshot redacts
  it as it does a row's.
- **Where the rules live.** The orders, the order after each one, and
  the file a change is written to are `kyubi-core`'s
  (`kyubi_core::room_order`, RO-1 to RO-8,
  [verification.md §70](verification.md#70-room-order)).

Reason: the owner's request. The settings keep the choice between runs
and let one account differ; the buttons make it a click.

### D176. Direct messages have a tab of their own on the space rail (accepted; what the Rooms tab lists is proposed)

The owner asked on 2026-12-21 for a button on the space rail for direct
messages, like the one for rooms outside spaces. D38 had proposed it.

- **The tab** stands second on the rail, after the rooms outside spaces
  and before the spaces, whatever spaces the account has. It lists every
  room the account has not left that its `m.direct` account data names,
  spaces excepted, also one that a space holds.
- **The Rooms tab no longer lists them** (**proposed**,
  [Q460](open-questions.md#for-the-user)): with both tabs side by side
  each direct room outside a space would otherwise be in both. Every
  room is still on at least one tab.
- An invitation to a direct chat is not in `m.direct` until it is
  accepted, so it is on the Rooms tab until then.
- **Actions.** `navigator::ShowDirect` (`space n m`, and
  `secondary-shift-d` in the `kyubi` preset) shows it, beside
  `navigator::ShowOutside`. The tab counts as the strip's second for
  `navigator::ShowNthTab`; the chords that count spaces (D119) do not
  count it. Revealing a direct room no space holds goes to it.
- A dot on either pinned tab says one of its rooms is unread, as a
  space's does.

Reason: the owner's request. The tab is one more answer of the core's
`tab_lists` (RL-23), so the rail, the reveal and the saved browsing
follow one rule.

### D177. Rooms and spaces are created and joined from the navigator (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 for buttons and UI to create or join rooms
and spaces from the navigator. D98 had placed the button.

- **The button** is a `+` after the rail's last space
  (`navigator::OpenCreateJoin`, `space n c`, and `secondary-n` in the
  `kyubi` preset). It opens a dialog in the navigator for the browsed
  account, which the dialog names, with three pages: a new room, a new
  space, and an address.
- **A new room** takes a name and whether it is encrypted, which it is
  unless the user turns that off. **A new space** takes a name. Both are
  created on the account's homeserver, invite-only, in the server's
  default room version (**proposed**: no choice of a public room or an
  address here). The dialog says that the name is not encrypted. A space
  asks for power level 100 to send messages in it, as the Matrix spec
  recommends, so that nobody writes into a room no client shows.
- **An address** is `#room:server`, `@user:server`, a room ID, or a
  `matrix.to` or `matrix:` link. It is read by the core's parser alone
  and goes the way a link in a message goes (LA-8 to LA-10): a room the
  account is in opens, and otherwise the account joins it, or starts a
  chat with the user. The dialog is the question LA-9 asks: its button
  names what it will do, "Join" or "Start a chat", for the address as
  typed, and nothing is sent before it is pressed.
- What was created or joined opens, and the navigator shows it. A room
  created while a space is browsed is not put in that space yet, and the
  dialog says where it goes ([TODO.md](../TODO.md)). The homeserver's
  public directory is not offered yet either.
- **Egress** (D16): inventory row 49 is the room creation; joins and
  chats stay rows 29 and 47.

Reason: the owner's request. Reusing the link's way for addresses keeps
one join, one chat and one parser.

### D170. The interface zoom, and a button's key in its tooltip (accepted; the choices listed as proposed are proposed)

On 2026-12-21 the owner reported that everything renders very small, and
asked for `ctrl-+`, `ctrl--` and `ctrl-0` to control a zoom kept in the
settings, for no image to turn jagged at any zoom or window size, and
for button tooltips to show the keyboard shortcut. D119 had kept
`secondary-0` free for it.

- **One percentage, `appearance.zoom`,** a whole number from 50 to 300,
  100 by default. The window's text size is 16 logical pixels times it,
  and everything the interface draws is measured in that text size
  (`theme::scaled`): text, icons, avatars, spacing, rows, docks and the
  frame. Hairlines, which are one pixel by design, and the distances a
  pointer must travel stay as they are. The display's own scale factor
  applies on top.
- **Three actions,** `app::ZoomIn`, `app::ZoomOut` and `app::ResetZoom`,
  on `secondary-=` and `secondary-+`, `secondary--` and `secondary-0`,
  in every preset and in text too.
- **Steps are levels** (*proposed*): 50, 60, 70, 80, 90, 100, 110, 125,
  150, 175, 200, 250 and 300. Zooming in goes to the nearest level above
  the zoom in force and zooming out to the nearest below, so a zoom
  typed into the settings that is no level joins them at the first step;
  at an end the zoom stays at 300 or 50. The core decides the next zoom
  (`appearance::zoom_after`).
- **Kept in the window's profile** (*proposed*): the setting's max scope
  is `profile`, and an action writes the profile's settings file, so
  that a profile can hold its own zoom and a press always takes effect
  over the application's value. A policy or `--set` that holds the
  setting still wins, and the status line says so.
- **Images follow.** D143 draws each raster image one image pixel to one
  device pixel, from the bounds it is painted at; those bounds now
  follow the zoom, so every zoom gets its own resize of the decoded
  image.
- **A button's tooltip ends with its key,** as a key cap, read from the
  keymap in force when the tooltip opens and where the button acts: its
  panel, or the focused panel for a button of the window. A button whose
  action no key reaches shows its words alone, and one with its word
  drawn on it has a tooltip only when it has a key.
- **A reset is to 100 %** (*proposed*), not to the application's value
  where that differs: the audit of the zoom's specification asked, and
  this is what the owner's `ctrl-0` does in most programs.

**Zoom, the word.** A zoomed *tab group* (`tab_group::ToggleZoom`) fills
the window; this record's zoom is the *interface zoom*, and the glossary
tells them apart.

Reason: the owner's request. Text units rather than a changed scale
factor because GPUI lets an application set the first (`set_rem_size`)
and not the second, and because docks are sized in text units already
(D17).

### D190. Images in messages show a preview the verified core chose (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 for basic image previews in the timeline,
where an image message showed only its file's name. This builds the
first part of [plans/media.md](plans/media.md) §1; the viewer, video,
spoilers, galleries and downloads stay in the plan.

- **The core chooses the file.** `kyubi_core::egress::preview_fetch`
  ([verification.md §82](verification.md#82-image-previews)) answers
  which one file a preview is fetched from, that it waits for a click,
  or that it is too large; `preview_limit` says how large the fetched
  body may be, and `preview_over` what a larger one means. An encrypted
  image is never previewed from a file the homeserver could read or
  swap. The limits of 8 MiB, and 64 MiB on a click, are **proposed**
  ([Q355](open-questions.md#for-the-user)).
- **The media rules stay the avatars'.** `media_loads` is asked for the
  server of the very file that would be fetched, before the wait and
  again just before the request. Avatars and previews share the code
  that reads the settings, the membership and the homeserver's
  configuration (`kyubi-matrix`, `media_rules.rs`).
- **The actor hands over pixels.** Fetching, decrypting, decoding and
  shrinking are the account actor's. The decode reads the four formats
  avatars may have, under limits of 8192 pixels a side, 192 MiB of
  pixels and 16 MiB for what a PNG packs beside them, one at a time over
  all accounts. The window gets RGBA of at most 640 pixels a side, which
  fills 320 design pixels at 200 % scale, and an interned key in place
  of the URI.
- **What is kept.** A file goes to the account's own media store only
  after it was decoded, so one that breaks the decoder is not read again
  at the next start. The store tells files apart by URI, and a server
  chooses the URIs of the files it has; so a decrypted file is kept
  under a hash of its keys and its own hash, and one message's image is
  never drawn as another's.
- **Drawing.** At the declared size within 320 by 320 design pixels
  (**proposed**), one pixel to one device pixel as D143 has it. A
  timeline scrolls while images come, so a preview is resized on GPUI's
  background executor, unlike an avatar, and its last size stands in
  until the new one is made. A window keeps 128 MiB of them
  (**proposed**; Q355's budget).
- **Asking for one.** A tile stands for an image that is not shown and
  says why. `timeline::ShowImage` (`g i`, or a click on the tile) loads
  it.
- **Egress (D16).** No new host and no new kind of request: inventory
  row 3 in [privacy-and-security.md](privacy-and-security.md) now names
  previews. What is new is when requests go out, which the row and the
  section on media say.

Not decided here: whether an unencrypted image in an encrypted room gets
a mark ([Q482](open-questions.md#for-the-user)), and whether the
account's own images stay shown once sent
([Q480](open-questions.md#for-the-user)).

Reason: the owner's request. Previews by the server's thumbnail cost the
least to fetch, and where encryption rules them out the file's size
decides, since a download cannot be stopped at a limit today.

### D185. Read receipts are drawn as the readers' avatars under a message's time (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 for read receipts as Sable and other
Matrix clients show them: the avatar of each person who has read up to a
message, at the right beside it, under its time.

- **Where they stand.** In a room's timeline and in a thread panel, each
  row's right edge holds a column of a fixed width under the time. The
  readers' avatars, 16 px and round, stand in it, flush right. Every row
  keeps the column free, read or not, so a receipt that moves from one
  message to the next changes no row's height or line breaks
  (**proposed**). Event panels follow nothing live and draw none.
- **Whose.** A person stands at the last message they have read, and at
  no other. The account's own receipt is not drawn, and neither is a
  sender's at their own message, which says as much already
  (**proposed**).
- **How many.** The newest receipt comes first, at the right edge. Up to
  three readers are three avatars, overlapping; of more, two are drawn
  and the rest are a count, `+n`, or `99+` where they are more than 99
  (**proposed**).
- **A row nothing draws**, such as a redacted message or a change of
  membership, has no place for avatars: its readers stand at the nearest
  drawn row before it, since they have read that one too.
- **Threads.** A receipt made for one thread (MSC3771) says nothing of
  the room's main timeline or of another thread. matrix-sdk 0.20.1 sorts
  the receipts before a timeline sees them (`EphemeralEvents::from_sync`
  in `event_cache/caches/aggregator.rs`, and
  `load_read_receipts_for_event` in matrix-sdk-ui): a room's timeline
  gets the unthreaded and the `main` ones, and a thread's its own. Kyubi
  draws what it gets, and tests pin the sorting. So a thread panel does
  not show somebody whose client knows no threads, and a room timeline
  that shows thread replies inline does not show somebody at a reply
  they read in the thread.
- **A person's own events count as reading.** The SDK takes everybody to
  have read up to the last event they sent, whether or not the timeline
  draws it. Somebody who joins therefore stands at the last message
  before their joining, and somebody who writes in a thread the room's
  timeline hides stands at the last message before that reply. The SDK
  does not say which receipts it made up, so kyubi cannot leave them
  out; the SDK's other clients show the same.
- **Who they are** is said by the group's tooltip, a line for each
  reader with their name, their user ID in the monospace face (D123) and
  the time of the receipt, and by `timeline::ShowRowNotes` in the status
  line. The group is a `Status` node labelled with the readers' display
  names, and the snapshot has their number; neither holds a user ID
  (D92, D25).
- **Nothing more is sent.** The receipts already arrive with the sync.
  Kyubi's own receipts go out as before, private by default, under the
  core's permit (D11, D61), so other people see the user's avatar only
  where `privacy.receipts.send` is `public` (`privacy.receipts.public`
  until D522). A reader's avatar image is fetched as every other avatar
  is, from the account's homeserver.
- **No "New messages" line yet.** The SDK's switch for receipts also
  turns on its read-marker row, which follows `m.fully_read`. Kyubi
  never moves that marker, so the line would stand where another client
  left it. The row is drawn as nothing until
  [Q470](open-questions.md#for-the-user) is answered.
  *Answered 2026-12-23:* [D520](#decision-records) draws a line of
  kyubi's own.
- **The core decides** which row a reader stands at, the order, and how
  many are avatars (`kyubi-core::readers`, verification.md section 78).

Reason: the owner's request. The fixed column costs some 40 px of a
message's width and buys a timeline that stands still while people read:
receipts move all the time, and a row that rewrapped with each would
move everything above it.

### D186. A line above the composer names the people typing (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-21 that kyubi show when others are typing.

- **Where.** A timeline panel has a line of its own between the rows and
  the composer, as tall with nobody typing, so neither the rows nor the
  composer move when somebody starts or stops (**proposed**). Thread and
  event panels have none: a typing notice names a room, not a thread.
- **Who.** Up to three people are named. Of more, two are named and the
  rest counted (**proposed**). Somebody without a display name is drawn
  by their user ID in the monospace face (D123), escaped (D130). The
  account itself is never among them; the SDK leaves it out. How many
  are named is one comparison with a literal, which stays in the shell
  and is pinned by a test (D88).
- **Until when.** Until the homeserver's next list, which it sends when
  somebody stops or their notice runs out. The line empties when the
  account stops syncing or leaves the room, since no list would come
  then, and when the room's timeline closes or is built again. A list
  still on its way at that moment is dropped.
- **Ignored users.** Kyubi has no ignore list yet. When it gets one
  (`m.ignored_user_list`), an ignored person is to be left out here and
  among a row's readers, which the SDK does for neither.
- **What says it.** The line is a `Status` node labelled with display
  names alone (D92), and the snapshot has the number (automation
  protocol 38). It is not announced: a screen reader would be talked
  over by people who start and stop.
- **Nothing is sent.** The notices already arrive with the sync, and
  showing them does not send the user's own, which stay off by default
  (`privacy.typing.send`, D11). So the user can see others type while
  they do not see the user type, as with receipts.

Reason: the owner's request. The empty line costs 18 px of height and
buys a composer that does not jump under the user's hands.

### D200. Kyubi is designed for the mouse and the keyboard alike (accepted; the choices listed as proposed are proposed)

The owner clarified R2 on 2026-12-22. That kyubi can be driven by the
keyboard alone was never meant to make the mouse second: the design had
given every mouse gesture a key and never asked the reverse. Kyubi is
neither a modal editor that also takes clicks nor an ordinary app with a
keyboard layer over it. Both ways of working are designed in from the
start.

- **Familiar at first sight.** Someone who has used Discord or Element
  knows what to do: rooms at the left, one conversation, its members
  beside it. What they click opens in that one place, the preview, whose
  tab bar is hidden, as if kyubi had no tabs and no splits, until they
  keep a room by writing in it (D99) and open another. Right-click
  menus, hover, scrolling, dragging and tooltips work where such a
  person expects them. Nothing in ordinary use needs a key, a command or
  a word of kyubi's own.
- **The mouse stays optional.** Everything can be done from the
  keyboard, in the fewest and easiest keys, and with keys that people
  who know vim, tmux or VS Code already have in their hands (D119).
- **Power is there when it is asked for.** Splits that watch several
  rooms at once, tabs, docks, links, bulk actions and automation do not
  show themselves until used, and are one drag, menu entry or key away.
  There is no beginner's mode to leave: it is one interface, and it
  grows with what the user does (**proposed**).
- **Each side is checked.** D25's rule stays: whatever the mouse does, a
  named action and a key do. Its counterpart is new: whatever ordinary
  use needs has a visible mouse path, where people look for it. An
  action that only a power user wants may be on a key and in the
  palette, whose entries take a click.
- **What a click opens stays in the one place** (**proposed**).
  Settings, the account manager and the other views opened by a click
  take the preview's place, as a room does, so that opening one does not
  bring out a tab bar.
- **A click on a room is ready to type.** Clicking a room in the
  navigator puts the keyboard in that room's composer, whether the click
  opened the room or it was open already. This supersedes the part of
  D99 by which a click left focus in the navigator. The clicked room is
  then the focused panel, so it sends the receipts D11 allows one, where
  before it sent none. `p` still looks at a room without entering it,
  and `enter` still focuses the preview.
- **The rest of D99 stays.** A draft or a sent message keeps a preview
  as a tab, and a click on a message still selects it and leaves the
  keyboard on the timeline's rows, where bare keys act on it. The owner
  chose this in answer to [Q500](open-questions.md#for-the-user), over
  previews that writing does not keep and over a composer that a click
  on a message leaves ready.

[ui-and-keyboard.md](ui-and-keyboard.md#for-newcomers-and-power-users-alike)
applies this and lists what the app does not do yet.

Reason: the owner's intent, which R2's wording had lost. Several faults
the owner reported on 2026-12-21, such as no right-click menus, dividers
that the mouse could not drag and buttons that did not name their keys,
came from designing for one side at a time.

### D206. A message's buttons show under the pointer, and lists have scroll bars (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 that what any chat app does by mouse work
here too. This record is what shows without a key being pressed.

- **Buttons.** The message the pointer is at shows its buttons, whether
  it is selected or not, and pointing selects nothing. A press on one
  acts on its message and selects it. The selected message keeps its
  buttons as before, each with its key and its name. Those of a message
  that is only pointed at are icons, with the name and the key in the
  tooltip (**proposed**): a key drawn on them would be wrong, since keys
  act on the selected message.
- **Scroll bars.** Each list that scrolls has a bar down its right edge
  that a drag moves. It is gpui-component's, so it shows as the system
  shows its own: always, while the pointer is at the edge, or while
  scrolling. It lies over the list and takes no width from it. A press
  on the bar beside its thumb moves the list there.
- **Keys.** Selecting a message shows its buttons, and each list's own
  keys scroll it. Hint mode labels the buttons of the message pointed at
  like any others, and labels no scroll bar.
- **A list that grows past its panel scrolls.** The thread list and the
  space browser cut off what did not fit. They scroll, and a selection
  that a key moves is brought into view.

Reason: until now a message had to be selected before anything could be
pressed on it, which nothing on the screen said, and a long history
could be crossed only by the wheel or the keys.

### D207. Dragging over messages selects their text (accepted; the choices listed as proposed are proposed)

The owner asked for it on 2026-12-22, with D206.

- **Where.** The text of a message in a timeline, a thread and an event
  panel. A double click selects a word, a triple click a line, and a
  click with `shift` extends, as everywhere else. A selection stays in
  the list it began in and may take in several messages (**proposed**).
  It ends when the message at one of its ends is scrolled so far that it
  is no longer drawn.
- **What is copied is what is shown.** A masked spoiler is copied as
  "(spoiler)", as the whole message's copy has it, whichever part of it
  the drag took in, and none of its text. Once revealed it is copied as
  text. A pill is copied without the space around its name. Each block
  and each message starts a line. The core decides which parts of a
  selected stretch are text and which are masked (component 86 of
  [verification.md](verification.md)).
- **What copies it.** `ctrl-c` (`cmd-c`) copies the selection from
  anywhere, the composer included when nothing is selected in it. With
  no selection and the keys on a timeline's messages it copies the
  selected message (**proposed**). `timeline::CopyText` (`y`, and
  *Copy text* in the menu) copies the selection when it takes in some of
  the selected message, and the whole message otherwise; the menu says
  which.
- **A drag presses nothing.** A drag that selected text and ends on the
  link, the spoiler or the summary it began on does not press it. A
  click still selects its message, and the keys act on the messages
  (D99).
- **Keys.** `timeline::SelectText` (`shift-v`) opens the selected
  message's text read-only under the messages, with its spoilers masked.
  The text field's own keys select in it, `y` or `enter` copies the
  part, or all of it when none is selected, and closes it, and `escape`
  closes it.

The selected text is kept in memory for as long as it is drawn. It is in
no log and no snapshot. A copy is a plain one, as a message's is.

Reason: copying a phone number or an address out of a message meant
copying all of it and cutting it down elsewhere.

### D211. The bundled emoji fonts are fitted to the text around them and to DirectWrite (accepted; the choices listed as proposed are proposed)

The owner reported on 2026-12-22 that emoji stand too close together in
Twemoji, that reactions cut emoji off, and that replies still draw the
system's emoji. One of the pictures also showed a flag of the United
Kingdom's countries drawn as a black flag. This amends D133's "The
bundled faces"; the rest of D133 stands.

- **Twemoji's spacing** (**proposed**). The font as built by nanoemoji
  draws a glyph 1.17 em wide in an advance of 1.245 em, so that two
  emoji nearly touch. `scripts/fit-emoji-font.py` makes the em larger
  and centres each glyph in a wider advance: 1.05 em of ink in 1.375 em,
  close to what Segoe UI Emoji does. OpenMoji keeps its own spacing,
  which has room round most drawings.
- **Sequences DirectWrite does not shape** (B166). DirectWrite drops
  `U+FE0F` and tag characters before it looks for a sequence's glyph.
  The script gives OpenMoji a ligature without `U+FE0F` for each it had
  with it. The flags of England, Scotland and Wales, which are a black
  flag and tags, get a private code point each in both fonts, `U+F0001`
  to `U+F0003`, and on Windows `kyubi_ui::emoji` draws that code point
  and zero-width joiners in the place of the sequence, with the same
  number of bytes, so every offset into the text holds. Only the drawn
  text changes: labels, copies and what is sent keep the sequence.
- **A reaction's box is as high as the tallest emoji** (B168). The box
  that cuts a long key with an ellipsis cuts everything outside it. A
  test measures every glyph of both bundled faces against it, so a new
  font version that does not fit fails the build. The system's face
  can't be measured that way.
- **The outline of OpenMoji's drawings stays.** Each of its emoji has a
  thin black outline by design, which on a dark theme shows as dark
  specks round a small emoji. Taking it off would change the artwork.

Reason: a private code point costs nothing in the data and is the one
spelling of these flags DirectWrite passes on whole. Changing how gpui
shapes text would mean carrying a patch of it.

### D165. The command palette lists commands in plain words, and only those that do something where it was opened (accepted; the choices listed as proposed are proposed; the order for a query superseded by D550 on 2026-12-23)

The owner said on 2026-12-21 that the command palette had no clear use:
obvious commands such as opening the settings were not to be found, and
those it showed, such as selecting the next account, did nothing. The
palette listed every action in the registry a handler stood ready for,
sorted by the action's name, and drew the first twelve without
scrolling. With a room open that was about 320 entries, and of the first
45 only "Add an account" did anything from there (counted 2026-12-21 at
`ce5895f`).

- **What it is for.** The palette answers "what can I do from here": a
  command found by typing a few letters of what it does, with its key
  beside it so that the key is learnt. It is not the list of every
  action; `kyubi-ctl actions` and the keymap's schema are that.
- **An entry does something.** An action is offered only where running
  it changes something, or says why it cannot. Each of `kyubi-ui`'s
  actions has a row in one table (`palette/catalogue.rs`) with its
  title, its group and the key context it works in, and the workspace
  leaves out those that would be refused or change nothing now (going
  back with no history, making equal the splits of a window that has
  none). A module's entry has the same in its `PaletteEntry`, whose
  `when` the palette now reads.
- **What is left out.** Actions that only move a selection, step to a
  neighbour, or answer a question on screen are keys, not commands:
  selecting the next account is offered as "Browse" with each account's
  name, and the next tab of the navigator as each space by name. A test
  names every action left out with the entry that does the same, or
  finds the key that every preset binds it to where it acts, so nothing
  is reachable by the mouse alone (R2).
- **A new action needs a row.** AGENTS.md's rule that a behaviour ships
  with a palette entry is met by a row in the table, or by a place in
  the test's list of actions left out, with its reason. The test fails
  on an action in neither.
- **Order** (**proposed**). With nothing typed, the table's order: what
  a newcomer looks for (find a room, open settings, open a new tab, open
  accounts, add an account), then the focused panel's commands, then the
  layout's. A query is ranked by the core as before (KT-9 to KT-11;
  superseded by D550 and D551).
- **Appearance** (**proposed**). The list scrolls, with twelve entries
  in view. An entry shows its title, its group and its key; the action's
  name is no longer drawn, but still finds the entry and is its
  accessible description.
- **The theme from the palette** (**proposed**). `appearance::SetMode`
  sets `appearance.mode` for the window's profile, where D145 puts an
  edit unless the user chooses otherwise: "Use the dark theme", "Use the
  light theme", "Use the system's light or dark theme".

Reason: the owner's report. A list that holds everything, most of it
inert where it is read, teaches the reader that the palette does not
work. The table costs a line for each new action, and buys a title
written for a reader rather than cut from a doc comment.

### D205. What a click opens stays in one place, and back leads through it (accepted; the rules for back are proposed)

The owner agreed on 2026-12-22 to close the gaps D200 found for someone
who uses only the mouse. This record is the part about opening and going
back.

- **A click on a room is ready to type** (D200). It opens the preview
  and puts the keyboard in the room's composer, also when the room is
  open already. A second click keeps the room as a tab and ends there
  too, and so does a click on a room in the navigator's *On screen* and
  *Open* on a room's menu. The action is `navigator::Write`, on `i` in
  the navigator, the key that goes to the composer in a timeline.
- **Settings, the account manager and the Features view are previews.**
  They open as the navigator's preview and take focus, whether by click,
  key or palette, so the next room takes their place. With no navigator
  open they land by the other rules, as before. What is typed in them
  does not keep them. An account manager that opens again begins at the
  account last selected in the window.
- **A view alone in its group has a header, not a tab bar.** In the
  centre, a group whose only panel is such a view draws a header with
  its name and a button that closes it, as a room alone draws its own.
- **The mouse's back and forward buttons** run `workspace::JumpBack` and
  `JumpForward`, wherever in the window the pointer is, and do not focus
  the panel under it first. A room they lead to is ready to type in, and
  with nowhere to go they leave the keys where they are. They do nothing
  while something over the panels has the keys (the palette, a menu, the
  room picker, the image viewer, hint mode, a setting's list of values)
  or a dialog is open in the focused panel (a poll, a report, an
  invitation, a file before it is sent, a new room): what is typed next
  would go to a room, and a preview's dialog would be lost.
- **Back leads to the room last looked at** (**proposed**). When no tab
  group has the jump list's current entry in front, back goes to that
  entry, and otherwise to the one before it. The room that a restored
  window shows with focus is the list's first entry. So back from the
  settings leads to the room they replaced and not to the one before
  that.
- **A closed room comes back as the preview** (**proposed**). When back
  or forward leads to something that no panel shows (a room, a thread, a
  space, or a room's members, threads or source), it takes the place of
  the preview and is the preview after it: the first preview tab of the
  most recently focused centre group that holds one. With no such
  preview it is made as before, a tab of the centre's most recent group.
  Without this, back made a second tab each time, since the room it
  leads to had been replaced by the one on screen.
- **The start panel's next steps are buttons,** with their keys beside
  them, in plain words. What only the keyboard does is not listed there;
  which-key, the palette and hint mode teach it.

Reason: a newcomer who only clicks should see one conversation, and find
their way back through it, without a tab they did not ask for.

### D210. The interface's icons are Lucide's (accepted; the heavier stroke superseded by D601 on 2026-12-23)

The owner chose it on 2026-12-22, from the comparison of icon sets in
[the research of 2026-12-21](research/2026-12-21-emoji-and-icon-sets.md)
and a check that Lucide has a drawing for each icon kyubi uses. It
supersedes the icons that came with D91's design, which a coding agent
drew for kyubi, and D138's sentence that the pencil, key and clock are
drawn by contributors.

- **Every icon but the mark.** Each `Icon` that `kyubi-ui` draws is a
  file of Lucide's. The nine-stroke mark (D129) stays kyubi's own.
- **The files are not changed.** They are copied from one release of
  `lucide-static`, under Lucide's names, into
  `crates/kyubi-ui/assets/icons/lucide/`. The code names an icon by what
  it is for (`Icon::Members`), and one table in `assets.rs` says which
  drawing that is. A new icon is taken from the same release
  ([how](dependencies.md#bundled-icons)); none is drawn by hand while
  Lucide has one that fits.
- **A heavier stroke.** Lucide draws a stroke of 2 on a grid of 24. Most
  of kyubi's icons are 11 to 15 pixels, where that is about one pixel
  and looks faint, so `assets.rs` gives GPUI each file with a stroke of
  2.4, about the weight of the icons before.
- **No choice of sets yet.** The owner also raised switchable icon
  themes on 2026-12-21. This record gives one better default and no
  setting; [TODO.md](../TODO.md) holds the question of a second set, and
  the table in `assets.rs` is where one would go.

Reason: one set drawn by one project to one set of rules reads better
than icons made one at a time, has a drawing ready for each new button,
and is the set gpui-component's own widgets ask for by name. Its licence
(ISC, and MIT for the drawings that come from Feather) is compatible
with the GPL.

### D212. Noto Color Emoji and Blobmoji2 are bundled too, in COLRv0 (accepted)

The owner asked on 2026-12-22 which other freely licensed sets have the
newest emoji, compared Noto and Blobmoji2 in COLRv0 beside their
originals and Twemoji, and chose to add both: "noto" with its gradients
flattened with care, and Blobmoji2 as its project publishes it. This
adds to D133's setting and faces; the rest of D133 and D211 stands.

- **The setting.** `appearance.emoji` also takes `noto` and `blobmoji`.
  Each draws every emoji cluster, flags too, in its bundled face, and as
  `system` where bundled colour faces are not drawn, exactly as
  `twemoji` and `openmoji` do. Under `system`, a flag the platform's
  face lacks is still drawn in Twemoji. The default stays `system`.
- **Noto** is built by `scripts/build-noto-font.sh` from Google's
  drawings. They are shaded with gradients, which COLRv0 lacks, so each
  gradient becomes one colour: its mean over the part of the shape that
  shows it. The middle of the gradient, the simpler choice, gives
  colours the drawing never shows (grey eyes on `U+1FAEA`). So does the
  mean where a gradient joins very different colours (a khaki face on
  `U+1F628`, which goes from blue to yellow), so such a shape is cut
  into two to four bands, each in its own mean, if it covers a tenth of
  the drawing or more. COLRv0 also holds at most 65,535 layers in a
  font, and the drawings have 110,166 shapes before any is cut. Shapes
  whose colours differ by at most 8 of 255 share a colour, and shapes of
  one colour are joined where nothing between them touches the one that
  moves, which leaves 61,964 layers with every drawing kept.
- **Blobmoji2** is the project's own COLRv0 font, its drawings
  unchanged. Its flags of the United States and India lack the stars and
  the wheel, as published.
- **Their names.** Both fonts call themselves "Noto Color Emoji", which
  is also the system's face on Linux, so the bundled files are renamed
  to "Kyubi Noto Emoji" and "Blobmoji2". Both are under OFL-1.1 and
  reserve no font name.
- **The newest emoji.** `unicode-properties` is held at Unicode 16 by
  gpui (D137), so the 16 characters new in Emoji 17.0 and 18.0 were read
  as text and drawn in no emoji face, whatever the setting. The shell
  adds them (`kyubi_ui::emoji::NEWER`). Twemoji and OpenMoji have those
  of 17.0 only. The list goes when gpui lets the crate move on.
- **Both are fitted as D211 fits Twemoji**: the spacing, the private
  code points of the three flags spelled in tags, and the test that no
  emoji is cut in a reaction.

Reason: the owner's choice, made from pictures at the sizes kyubi draws.
COLRv1 and bitmap fonts would keep Noto's shading, but GPUI 0.3.0 draws
neither on Windows.

### D220. Features that wait land in one CI run (accepted; its last day amended by D229 on 2026-12-23, and its six features a run by D335 on 2026-12-25)

On 2026-12-22 about ten finished branches waited, landings went one at a
time, and one took 25 to 43 minutes. The owner asked for as much work as
possible in the days that followed, so the queue would only have grown.
It amends D93, under which a landing checked one feature, and the owner
accepted that on 2026-12-22 for the days until 25 December alone.

- **It ends by itself.** From 2026-12-25, 00:00 UTC, `scripts/land.py`
  lands one feature a run, as before. A run that is going by then ends
  as it began. `scripts/land_together.py` holds what only shared runs
  need, and goes after that day ([TODO.md](../TODO.md)).
- **A landing is a request.** `just land` pushes `land/<branch>`, a
  commit on the branch's head with the landing's message and no files,
  so that no workflow runs for it. Whoever finds `ci/landing` free puts
  the waiting requests there as one commit each, up to six, and CI
  checks the last. Nobody coordinates: every script watches the run its
  feature is in, and the first to see it pass pushes master, so a
  feature lands although the machine that asked is gone.
- **What is checked stays the same.** Every job runs, on the exact
  commit master moves to. What changes is what is known of the commits
  below it: they passed the full run together with what landed on top of
  them, not alone. A bisection can meet such a commit that fails by
  itself; the features of one run are then told apart by hand.
- **A batch that fails is halved.** The next run takes at most half of
  its features, then half of those, until the culprit is alone. Its
  landing fails as before and the others land. A batch of six with one
  culprit costs two or three failed runs, and a failed run ends at its
  first failure. If a feature of the batch is withdrawn, it takes the
  blame, and the others may share a run again.
- **Six at most**, since a larger batch fails more often and takes more
  runs to take apart. Six is a guess, to be changed by what the queue
  shows.

Rejected: checking several landings at once, each on top of the one
before, as GitHub's merge queue does. GitHub runs at most 20 jobs at
once for this account and a full run is 14, so two runs side by side
take about as long as two in a row. The merge queue itself needs pull
requests, which D93 decided against, and GitHub's documentation offers
it to repositories owned by an organization, which this one is not
([Managing a merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue),
read 2026-12-22).

### D221. Additions to the records merge by themselves (accepted)

Nearly every feature adds a D-record at the end of this document, a bug
to the ledger and its family table, or a done item to `TODO.md`, and git
calls two additions at one place a conflict. On 2026-12-22 that stopped
most landings that waited for another.

`scripts/merge_records.py` settles two kinds of conflict, in `TODO.md`,
this document, the ledgers, `open-questions.md` and `verification.md`:

- both sides added whole entries where the base has nothing: both stay,
  numbered ones in the order of their numbers, and each side's in the
  order that side has them;
- both sides added bugs to a row of the bug ledger's family table: the
  row gets both, counted anew.

A number both sides took, an entry either side changed, text that is no
whole entry and every other file stay conflicts. `just land` uses it for
the commits it makes, and `just merge-records` for a merge in a
worktree. Tried on every pair of the twelve branches on origin that day,
it settled the records in most of the pairs that conflicted.

Rejected: git's `union` merge driver, which keeps the lines of both
sides and mixes two entries wherever they share a line, such as a blank
one; and a file for each record, which would end the conflicts but break
every link to a record.

### D222. GPUI and its components are compiled with optimizations in dev builds (accepted)

`[profile.dev.package]` in the root `Cargo.toml` sets `opt-level = 1`
for `gpui`, `gpui-base` and `gpui-component`. Kyubi's own crates stay
unoptimized, and debug assertions and overflow checks stay on in all of
them, so the tests check what they did.

The 50-seed run of the view tests (`test-ui`) is the longest job of a
landing: 18 minutes on Linux and 27 on Windows in one run of 2026-12-22,
34 and 39 in another on slower runners. Most of that time passes inside
GPUI. Measured that day on a Linux machine with four cores, `kyubi-ui`'s
643 tests at five seeds took 409 s of processor time before and 202 s
after, and all passed. Compiling the GPUI crates and everything above
them without a cache took 3 minutes instead of 1 min 45 s. Nothing was
measured on Windows.

`ci-plan.sh` now saves master's caches anew when a workspace's
`Cargo.toml` changed too, since the profiles are part of what a cached
build depends on.

Rejected: optimizing every dependency. The slowest test ran 3.7 times
faster instead of 2.6, but a build without a cache took 19 minutes
instead of 7 on the same machine, with other tests running beside it.

### D223. Additions to lists, tables and Rust code merge too (accepted)

[D221](#decision-records) merges whole entries that two features added
to the records, and still does. But every feature with a new verified
component also adds its name to the same sentences and tables, so on the
evening of 2026-12-22 no two of the six that waited could share a run
(D220). `scripts/merge_records.py` therefore also settles:

- rows both sides added to a table of the records and items they added
  to a list there, by their numbers;
- words both sides added to a sentence or a table's row, in
  `implementation/verus.md`, `ui-and-keyboard.md`, the tables of the
  records and the comments of Rust code, if neither took a word out;
- lines both sides added to Rust code where the base has none, and names
  both added to one import. Each addition stands without the other, so
  one after the other does too; `rustfmt` puts them in order, also where
  git saw no conflict, and CI compiles and tests the result like any
  landing.

A number both sides took, code or words either side changed or took out,
and every other file stay conflicts. Up to three of those six merge
together now; what keeps the others apart is code and prose that two of
them changed. That two features merge does not say that they compile
together: of the ten that waited, two pairs did not, since one side
matched on every case of an `enum` to which the other had added one. CI
finds that, at the cost of a run.

Rejected: compiling each batch before it goes to CI. It would find those
clashes sooner, but nothing compiles on the user's machine (D93), and a
cloud session without a warm build can take as long as CI does to fail.

### D224. Entries that two features took out merge too (accepted)

A feature that finishes an open item takes it out of `TODO.md` and adds
it under *Done*. Where two features finished neighbouring items, git
sees one conflict, though neither touched the other's item, and on
2026-12-22 that alone kept two features out of one CI run (D220).
`scripts/merge_records.py`, which merges what both sides added
([D221, D223](#decision-records)), therefore also settles a conflict in
the records where each side only took out whole entries that the other
left as they were: all of them go.

An entry that both sides took out, or that one changed, stays a
conflict: two features that finish the same item have done the same
work, which someone has to look at.

### D225. Neighbouring table rows that each side changed merge too (accepted)

Git also calls it a conflict when two features each change a row of a
table and the rows are neighbours, as in the tables of
[verification.md](verification.md). For the reason of
[D224](#decision-records), `scripts/merge_records.py` takes each row
from the side that changed it, in the documents of the records and of
lists, if both sides have as many rows there as before and no row's
first cell changed. Words may have been taken out: the other side did
not touch that row. A row that both sides changed follows
[D223](#decision-records), so it merges only if both added words.

### D226. A landing raises the automation protocol's number (accepted)

Most features add a field to what `kyubi-ctl` reads and raise
`PROTOCOL_VERSION`, so two of them conflict on that one line and on its
copy in the schema's snapshot, though the schemas merge. On 2026-12-23
seven of the features that waited raised it, and only one of them fitted
in each landing.

`scripts/merge_records.py` settles that line, in those two files alone,
if both sides raised the number: the feature that lands second keeps its
own number if it is higher than the landed one, and otherwise gets the
next. The higher of the two is not enough, since two schemas would then
share it. The test that pins the schema still judges the result.

Two limits. If both sides took the same number, git sees no conflict and
keeps it, as before this rule. And a field's comment that says since
which protocol it is there keeps the number its author expected, which
may be lower than the one it landed with; the snapshot's history has the
true one.

### D227. The 50-seed view tests run in two halves (accepted)

`test-ui` runs twice on each system in `ci.yml`, as `just test-ui 1/2`
and `just test-ui 2/2`. nextest deals the tests out in turn over the
whole list (`--partition slice:m/n`,
[partitioning](https://nexte.st/docs/ci-features/partitioning/), read
2026-12-23), so each test runs in exactly one half, with its 50 seeds as
before. `gate` needs both halves on both systems.

The job was the longest of a landing again. Within a night of merged
features its tests grew from 949 to 1,111, and its test step on Windows
from 23 minutes to between 31 and 38. No other job the gate needs took
more than 23 minutes in those six landings. In run 51234013616 on
Windows, 3 minutes of the step went into compiling and 27 into the
tests. By the time each test took there, the halves hold 52 and 55
minutes of a processor, so a half should take about 18 minutes; that is
an estimate.

The price is two more of the 20 runners GitHub gives the repository, and
a second compilation of `kyubi-ui` on each system.

Rejected: fewer seeds, which would weaken the check; and three parts,
since the other jobs would then decide the length.

### D228. Master's second run holds only the jobs that save a cache (accepted)

Where `gate` has passed on the very commit that reaches master, `ci.yml`
runs nothing there, unless a lockfile, a workspace's `Cargo.toml` or the
toolchain changed or one of the build caches is missing: only master's
run can save those for every other branch. It then ran every job. Now it
runs `clippy`, `test`, `e2e` and `gui-linux`, which save the caches, and
leaves out `test-ui`, `verify`, `gui-windows`, the leak tests and `fmt`,
which save none and passed on that commit already. A commit on which
`gate` has not passed is still checked whole.

Four of the seven landings from the evening of 2026-12-22 to 05:01 UTC
the next day set such a run off. Those that ended took 31 to 53 minutes,
always beside the next landing, whose jobs wait for the same 20 runners.
At 05:20 UTC eleven of the 17 jobs of a landing had waited for nine
minutes, and master's second run held six runners, four of them for jobs
that save nothing.

### D229. Features share a CI run until 4 January 2027 (accepted)

The owner extended [D220](#decision-records) on 2026-12-23, from
2026-12-25 to 2027-01-04, 00:00 UTC. More than 20 finished features
waited that day, and a run of its own for each would have held the queue
up for days. Everything else in D220 stays as it is, its end included:
from the new date on, `scripts/land.py` lands one feature a run by
itself.

A script that is already waiting keeps the date it started with, and so
does one started from a branch without this change. From 2026-12-25 on
such a script takes no other feature along when it starts a run, though
others may still take its feature along. Merging `origin/master` and
starting the landing again gives it the new date; the request keeps its
place.

### D230. A flag that sends through another account than the composer's asks first (accepted)

Decided on 2026-12-22, as an addition to D132, whose text stands. D132
asks before a broadcast through more than one account, in the picker and
after a flag alike. The audit of `kyubi-core::broadcast` found the case
between: `--group`, `--shown` or `--open` can pick rooms that are all
open through one account that is not the composer's, and D132 then sends
without a word.

- **What asks.** After a flag, while `broadcast.confirm_accounts` is not
  known to be `allow`, a broadcast also asks first when any of its
  targets goes through another account than the composer's. The dialog
  is D132's: it names every account that sends.
- **What does not.** From the picker nothing changes: it shows the
  account of every row, so one account alone does not ask, whichever it
  is. `allow` silences this question as it silences the one on several
  accounts, and never a target's own `composer.confirm_send`.
- **Placement.** `kyubi_core::broadcast::plan` is told the composer's
  account after a flag, and told of none after the picker (BR-6).

Reason: which account acts is never in doubt (D38). The composer names
its account, the picker names each row's, and a flag skips the picker,
so without a question the user would learn only afterwards that another
account had posted.

### D232. A file sent to several rooms is reviewed once and uploaded for each (accepted; the choices listed as proposed are proposed)

Decided on 2026-12-23. [Q410](open-questions.md#for-the-user) lets a
broadcast carry a file, and [D132](#decision-records)'s plan says how it
goes. This record fixes what the plan left open.

- **It starts in the review dialog** (proposed).
  *Send to several rooms…* there (`attachment_review::SendToRooms`), or
  the key that opens the picker from a composer, opens the same picker
  with the file. The caption goes with it as the message. The dialog
  stays until the sending starts, so closing the picker leads back to
  it, and the composer's own draft is left alone.
- **One processing step, under one room's settings.** The file is
  processed and reviewed once, as the settings of the room it was
  attached in say. The user sees one result and confirms what was found
  once.
- **A permit and an upload for each target.** Each target's actor asks
  the core for an `AttachmentPermit` of its own, with its account, its
  room and `privacy.attachments.unstrippable` as it holds there, or for
  the thread. A room that refuses what was found does not get the file,
  whatever the user confirmed, and the status line says so. Each target
  has its own upload through its own account's client, with a fresh key
  where the room is encrypted, so no two of the messages share an
  address or a key.
- **What was found stays in sight** (proposed). The user confirmed it
  with one room in mind, so the picker and the question name what the
  file still holds, also where a target's own
  `privacy.attachments.strip` would have taken it out.
- **No upload is shared between rooms of one account.** It would save
  bandwidth, and would show the homeserver which encrypted messages hold
  the same file.
- **A file has longer to arrive.** The five minutes of D231 are for a
  message. matrix-sdk 0.20.1 gives one try of an upload five minutes, or
  a second for each 125 kB where that is longer, and tries three times.
  A file's send is given up five minutes after all of that.
- **An account that stops with a send in hand** leaves the message in
  its queue for the next start, as D322 says of every send. The status
  line says that it may still go out, and does not offer to send it
  again.
- **The question shows the file** by the name it is sent under, its type
  and size and its small picture, and says that the same file from
  several accounts links them.

Reason: the review is where the user sees what would leave the machine,
so the way to several rooms starts there and no file can go round it.

### D233. Each account runs on a tokio runtime of its own, which ends with it (proposed)

Chosen on 2026-12-23 for bug B184 ([bug-ledger.md](bug-ledger.md)). It
replaces "one multi-thread runtime hosts every account actor and every
matrix-sdk task", which this document said without a record.

- **What runs there**: everything of the account from the building of
  its client on: its actor, the tasks matrix-sdk starts by itself, and
  its connections. A login has a runtime too, for its client and what
  the SDK begins with it, which ends before the account starts on
  another or anything of a failed login is deleted.
- **When it ends**: once the actor has ended, or was not started. What
  is left on the runtime is dropped where it stands and its connections
  close, whatever they carry. An actor that is told to stop and has not
  ended after two seconds, because a step of its end hangs, ends with
  the runtime. Every stop of the account, one that comes late too, is
  answered after that, so a removal deletes nothing that is still in
  use.
- **Writes that have begun are waited for**: work on the runtime's
  blocking threads, such as a write to the account's stores or of its
  session to a keyring, has 30 seconds to finish, or five when kyubi
  quits. What the two-second limit can lose is a second refresh of the
  account's tokens behind a write that hangs.
- **What the send queue keeps stays in the store.** A file whose upload
  was cut goes out at the account's next start.
- **What the operating system already took is sent.** That is what fits
  its buffers, a few MiB on Linux over loopback. Windows takes a write
  of any size whole, but over TLS, which every account that connects
  directly uses, the file is handed to it in pieces of 64 KiB at most.
- **Cost**: two threads for each account that runs.

Reason: D322 promises that "Require Tor" ends every connection it
refuses, and matrix-sdk 0.20.1 gives no way to keep that promise. A
room's sending task holds the client until its request has an answer,
switching the queue off ends no request under way, and `reqwest` 0.13.5
has no way to close a connection it holds. Taking the file out of the
queue would end the upload and lose the file. The SDK also starts other
tasks that a kyubi account cannot reach (key backup, the event cache),
and the runtime ends those too, without a list that a new release would
make incomplete.

### D231. How a broadcast's sends end, and what its picker leaves to the user (accepted)

Decided on 2026-12-22, while [D132](#decision-records) was built, whose
text stands. The plan left these cases open or said otherwise.

- **Every send has one outcome.** The actor answers a send of a
  broadcast once: sent, or failed. A send that fails, or that has no
  outcome after five minutes, is taken back out of matrix-sdk's send
  queue, so a message reported as failed does not go out later by
  itself, and a retry cannot send it twice. When the server had it
  already, it is reported as sent. A request still on its way after the
  five minutes counts as failed too, and matrix-sdk redacts the message
  if the server takes it after all. If the store refuses to take it out,
  the message stays queued, the failure says so, and only the user's
  retry touches that queue again.
- **The room's queue.** matrix-sdk stops a room's send queue when a send
  fails for good. The plan had only the user's retry start it again. The
  actor starts it again at once when only the broadcast's own message
  stopped it, since that message is gone and the queue would hold back
  the user's next ordinary one. A queue that was stopped before the
  broadcast, or that holds other unsent messages, is refused, and only
  the user's retry starts it.
- **A thread read with another account's keys.** A reply to an event
  that the key pool decrypted asks first (D46, D80). A broadcast has no
  such question for one of its rooms, so a thread whose root was read
  that way is refused in it, and counted as not sent.
- **Where the flag applies.** `features.broadcast` has room scope, as
  every module's flag has; the plan and configuration.md said profile.
  It decides where a broadcast may be begun. It does not take a room out
  of the picker opened elsewhere: the room's power levels say whether
  the account may write there.
- **What was not reached stays named.** The status line names the rooms
  that did not get the message, and why where the user can do something
  about it, until they get it or the user dismisses them. A room that
  cannot receive when the others are sent to again stays on that list. A
  message that may still go out by itself is not offered to be sent
  again.
- **No picture is fetched for the picker.** It lists rooms of every
  account, so asking for a room's avatar would have several homeservers
  asked at about the same time (D11). It draws the pictures that are
  here already, and initials otherwise.
- **What a tick means under a filter.** While the filter hides rooms, a
  parent's checkbox stands for the rooms still listed beneath it, so no
  room is ticked that the user cannot see. Ticking every match with an
  empty filter is refused, because it would tick every room of every
  account.
- **A slow account.** An account that has not listed its rooms after
  three seconds is listed without them, and the rest can be sent to.

Reason: a broadcast is watched less closely than one message, so what it
reports must be final, and nothing it leaves behind may act later on its
own.

### D234. Which send queue a broadcast is refused by, and what stops one (proposed)

Chosen on 2026-12-23. It corrects two sentences of
[D231](#decision-records), whose other text stands, to what matrix-sdk
0.20.1 does and `kyubi-core::broadcast_queue` was proved for
([component 91](verification.md#91-a-broadcasts-message-in-the-send-queue)).

- **What stops a queue.** D231 says that matrix-sdk stops a room's queue
  when a send fails for good. It is the other way round: a failure that
  may pass stops the queue. A message that failed for good is marked in
  the store, and holds up what is behind it while the queue runs on.
- **Which queue is refused.** D231 refuses a queue that holds other
  unsent messages, and lets the user's retry start it. A queue is
  refused when it is stopped, which a retry starts, or when a message in
  it failed for good, which a retry cannot help: the user sends or drops
  that message first. Messages that only wait refuse nothing.
- **Known limit.** A message the user drops in the room's timeline just
  as its broadcast's wait ends for another reason is reported as sent,
  since the queue only says that it is no longer there. The room lacks a
  message the user dropped, and never has one twice.

Reason: the two sentences were written before the library's source was
read for the proof. Following them would refuse a broadcast to every
room with a message on its way.

### D235. A message is forwarded to several rooms by ticking them in the list (proposed)

Built on 2026-12-23. The owner asked for a way to select several rooms
when forwarding. It adds the case that [D252](#decision-records) lists
as not built; what D252 says of one room stands.

- **Each room of the list has a tick box.** A click on it, or `tab`,
  ticks the room; `shift-tab` does so and goes up. With nothing ticked a
  click or `enter` forwards to one room exactly as before, so the common
  case costs nothing.
- **Once a room is ticked, the list only ticks.** A click on a row and
  `enter` tick or untick it, and the switcher's other keys do the same.
  Only the button under the list and `secondary-enter`, the key of a
  broadcast, send. A press meant for one more room must neither send the
  message to the rest nor drop the ticks.
- **It is sent as a broadcast** ([D132](#decision-records), D230 to
  D234), without a second list: the same rooms can receive, the same
  question comes when several accounts would send or a room asks, one
  message at a time goes out in each account, and what fails can be sent
  again. A room that cannot receive the message says why and cannot be
  ticked. One that is ticked when its account loses its connection keeps
  the tick, says why, and can be unticked. A room of two accounts is
  ticked in one of them. Going back from the question opens the list
  with its ticks.
- **A text goes out at once,** also with one room ticked, and the window
  stays where it is. That is the difference from D252, where the
  composer shows what will be sent: here the list shows the message, the
  rooms, how many go through which account, and a button that says
  "Send". No composer and no draft is touched.
- **What is sent** follows D252: nothing names the room or the sender it
  came from, nobody is mentioned, and an emote becomes a text. A person
  the message links to is only a name (D410); a link to a room stays,
  since it is often what the message is about. The row is read when the
  message is sent, and once more after a question: a message deleted or
  edited meanwhile is refused. A text without formatting goes as it is.
  One with formatting is written as Markdown and read as such in every
  room, whatever `composer.markdown` says there: the setting is about
  what is typed, and no room is opened to read it. A message that no
  Markdown hides again is refused.
- **A file is reviewed once,** in the first ticked room that can receive
  it, which opens for it as in D252. The review names all the rooms and
  the accounts, and its button sends to them by D232: each account
  uploads for itself. From that press on nothing in the review changes,
  and closing it stops the file while no room has it. The first room's
  settings say how the file is processed, and each room's own whether it
  may go there.
- **The module decides.** Where `features.broadcast` is off for the room
  the message is in, the list has no tick boxes.

Reason: other clients put a tick box in the list they forward from, so a
newcomer finds it, and every rule that keeps a broadcast from linking
accounts or reaching a room twice already exists. Opening the
broadcast's own picker instead would have replaced the list, and its
order, at the first tick.

### D236. A mention stays one in a message to several rooms (accepted; the choices listed as proposed are proposed)

Built on 2026-12-23. It carries out what the owner answered to
[Q407](open-questions.md#for-the-user) and D132 records, and supersedes
D410's line that a message to several rooms calls nobody.

- **People and rooms are links** in every target, and a person is in the
  message's `m.mentions` too. The homeserver notifies only members, so
  elsewhere a person is a link and no more. That a link tells a room of
  somebody it may not know was weighed in Q407.
- **`@room` is `@room`** in every target. Where the account may not
  notify the room, the message goes without that effect, and the
  picker's row says so. The word typed out, without taking it from the
  menu, is text, as in any message.
- **The composer's account makes the links.** A mention in a draft holds
  a key that only this account can read; to another one it is somebody
  else. So the account's actor turns the keys into links before the
  rooms are offered (`BroadcastCommand::Carry`), and no key is in what
  is handed to the accounts. If the account does not answer, nothing is
  sent, since names would notify nobody (**proposed**).
- **What notifies is said before it goes** (**proposed**). A message
  notifies people in a target when it mentions a person, and everyone
  there when it holds `@room` and the account may notify that room. The
  picker and the question say in how many rooms `@room` may notify
  everyone, and how many people are mentioned. A send goes on without a
  question only when nothing it notifies now, in any target, is missing
  from what was last shown for that target. So a flag and a second try,
  which show no list, ask first when the message notifies somebody, also
  through one account; and when a room's level changes after the picker
  or the question was drawn, so that `@room` would now notify a room
  that was said to stay quiet, the question is asked with the new
  counts. Fewer notifications than shown ask nothing.
  `broadcast.confirm_accounts` does not silence it, as it does not
  silence a room's own `composer.confirm_send`. The rule is BR-15 of
  [component 49](verification.md#49-sending-to-several-rooms).
- **The links are the account's** (**proposed**). They hold user and
  room IDs, so for a message to several rooms the interface holds what
  D410 says it does not; it never prints them. When the account the
  message was written in is removed, a message that waits to be sent
  again keeps the names alone, which notify nobody.
- **What stays.** A custom emoji goes out as its name (D512), a file's
  caption mentions nobody, and a forwarded message calls nobody (D410,
  D235).

Reason: the owner chose it. The rest keeps a message that is written
once from notifying more people than its writer saw.

### D240. Each active profile has its own workspace, and a switch changes which one a window shows (proposed)

Chosen on 2026-12-22 for the profile switcher (D134;
[Q347](open-questions.md#for-the-user), switching in place). It changes
how D118's switch works, not what D118 saves.

- **One workspace entity per active profile.** It holds that profile's
  accounts and no other's, drains their events while it is not shown,
  and keeps its drafts, scroll positions and selections. Activating a
  profile makes one and restores the profile's saved layout into it; a
  switch between active profiles puts the other workspace in the window
  and changes nothing in either. D118's first form, one workspace whose
  layout was replaced, is withdrawn: it left the old profile's accounts,
  rail and per-panel state in the window it switched away from.
- **The window's own state follows the shown workspace.** Its title,
  theme, capture exclusion, bounds, key overlays and the host of the
  feature modules belong to the workspace shown. A window may be
  captured only when both the profile it leaves and the one it enters
  allow it, until the new profile's first frame has been drawn.
- **No profile active.** After the last active profile is disconnected,
  or when launch asks, the window shows the list of profiles and nothing
  else. No account runs and no store is open.
- **At a quit** each profile stops at its own moment within ten seconds
  (Q414), all of its accounts together. The moments are drawn apart, so
  two can fall on one instant, as two unrelated ones would. The delays
  within a profile apply when it is disconnected, not at a quit. The
  window closes at once and the process ends when the last has stopped.
- **What connects, shows and stops is the core's**
  (`kyubi_core::profiles`,
  [verification.md §92](verification.md#92-profiles)). The shell keeps
  one table of profiles for the process, carries out each step and
  reports when a profile has stopped.
- **One window for now.** A second window on another profile is a
  `TODO.md` item: the components' theme is one per process (Q424), and
  the actions that name "the window" need a rule for two.

Reason: isolation by construction. A view cannot act through an account
its workspace does not hold (D37), so nothing has to be filtered, and a
switch cannot lose a draft.

### D241. How a profile is named, listed and chosen at launch (proposed)

Chosen on 2026-12-22, answering
[Q356, Q412 and Q416](open-questions.md#for-the-user) as proposals the
owner may change.

- **Which profiles there are.** `default`, every profile an account of
  the registry names, and every profile with a settings directory. None
  is made by naming it on the command line.
- **Names.** A profile keeps its name as its file name
  (`^[a-z0-9][a-z0-9_-]{0,31}$`); `last` and `ask` are not offered for a
  new one, since `application.start_profile` gives them a meaning, nor
  are `default`, `private` and the device names of Windows (`con`,
  `com1` and the like), which name no directory there. The user types
  any text; `profile.label` (profile scope) keeps it and the core
  derives the name. Renaming changes the label and moves nothing. Both
  are readable in the settings directory, as every setting is, and the
  form says so.
- **Launch.** `kyubi --profile <name>`, else
  `application.start_profile`: `last` (the default), `ask`, or a name.
  `last` is the profile last shown, kept sealed in `session/windows.enc`
  (D32). With no record of one, a first start, `default` is activated; a
  session that ended with no profile active asks. A name that is no
  profile connects nothing: the command line is refused, the setting
  shows the list, and so does a `last` that is gone. A profile is never
  activated in the place of another.
- **Logs** name no profile: a profile's name can say what it is for
  (D22).

Reason: a wrong guess at launch connects accounts the user did not ask
for, so every doubtful case asks instead.

### D242. An account moves to another profile by ending in the one and starting in the other (proposed)

Chosen on 2026-12-22 for D37's registry edit, which D134 needs: accounts
added before there were profiles are all in `default`, and separating
them must not take a new login, which would make a new device and lose
the old one's keys.

- **One order.** The account's panels close and its place in the old
  profile's workspace is given up; its actor ends; the registry is
  written; and only then does the account start in the other profile, if
  that one is active. What was kept in memory of it among the old
  profile's own users and in its key pool is forgotten, and set-aside
  copies of the windows' layouts, which may name its rooms, are deleted.
- **A write that fails** leaves the account in its old profile, where it
  starts again.
- **Nothing else changes meanwhile.** While an account is on its way no
  profile starts or stops: one that did could miss the account or start
  it a second time. It is refused, as disconnecting a profile is, while
  another account is being added, read or removed, and asks once more
  while something is still being sent.
- **Nothing is signed out.** The account keeps its device, its keys, its
  data and its own settings, which from then on resolve over the new
  profile's.
- **What it cannot do is said where it is chosen**: whoever has seen the
  account beside the others can still link them. For an account that
  must not be linked to its past, a new one is the answer.

Reason: at no moment do two profiles hold the account, so neither
profile's isolation (D37, D46) has a gap during the move.

### D250. A message is edited in the composer and deleted after a question (accepted; the choices listed as proposed are proposed; that an edit keeps its message's mentions superseded by D410 on 2026-12-22)

[ui-and-keyboard.md](ui-and-keyboard.md#the-composer) has promised both
since the first keymap: `e` and `up` edit, `shift-d` deletes. Built on
2026-12-22 as follows.

- **What may be edited.** The account's own text messages and emotes,
  and the captions of its own files, images, audio and video, while the
  account's own client reads them. Not a notice, a poll, a sticker or a
  message that failed to send. A message that still waits to be sent is
  edited before it goes out; one on the wire at that moment goes out
  first and is replaced after.
- **An edit starts from what the composer can send again.** The draft of
  an edit is the message's `body`, where sending that would give the
  formatting the message has; else the Markdown kyubi writes from its
  formatting, on the same condition; else `body`, which loses formatting
  the composer has no way to write. A message that hides text (a
  spoiler) is never opened from a `body` that does not hide it: where
  neither draft gives the message again, the edit is refused and says
  why.
- **The earlier draft waits.** An edit puts the composer's draft and its
  reply target aside. Sending the edit, or `escape`, brings them back.
  Going from one edit straight to another keeps the first draft aside,
  not the unfinished edit.
- **An edit that changes nothing is not sent**, and one emptied of its
  text asks to delete the message (**proposed**). Emptying a caption
  takes the caption away.
- **An edit is a send.** It takes the send-as check's permit, asks where
  `composer.confirm_send` asks, and acts only on a message of the
  panel's own context. While an edit is open a leading `/` is text and
  runs no command.
- **An edit goes with its composer.** While it waits for the actor or
  for a confirmation no other edit begins in the panel. Cancelling it
  takes its question away, so that a cancelled edit is never sent. A
  loaded layout carries it with the composer and the draft it put aside.
- **An edit is read as it was written for.** It says whether the room's
  composer read Markdown when it began, and the account refuses it where
  `composer.markdown` is something else by now: the marks of a spoiler
  sent as typed would show what they hide.
- **An edit keeps what the user did not touch**: an emote stays an
  emote, a reply a reply, and the message's mentions stay as they were
  (**proposed**, until the composer has mentions of its own).
- **Who may delete.** The account's own messages, where the room lets it
  redact, and other people's where its power level allows. The entry is
  offered only then. A message that has not reached the homeserver is
  dropped from the send queue instead.
- **Deleting always asks**, in a dialog that names the account and says
  that the homeserver removes the message for everybody. For a message
  read with another account's key the same dialog carries that warning
  (D46): one question, not two. The answer holds for what the question
  said: it confirms no other send of the session
  (`composer.confirm_send = first-in-session` still asks), and one that
  said the message has not been sent yet never redacts it. No reason is
  asked for (**proposed**); a moderator's reason can be added later.
- **Keys and the mouse.** `e` edits and `shift-d` or `delete` deletes
  the selected message, `up` in an empty composer edits the account's
  latest message that can be edited, and the message's menu has both.

Reason: `Timeline::edit` replaces the whole message, so an edit that
started from a text without the message's formatting would drop it
without a word, and with a spoiler would publish what it hid. Setting
the draft aside is what the design already promised, and the one rule
that keeps a half-written message safe from a stray `up`.

### D251. What was not sent is said over the composer, and a moderator may give a reason (accepted; the choices listed as proposed are proposed)

Built on 2026-12-22, on top of [D250](#decision-records).

- **The failure is said where the next message is written, for the whole
  room.** matrix-sdk sends a room's requests one after another: its
  messages, edits, deletions, reactions and poll answers, and those of
  its threads. One the homeserver refused stays at the head until the
  user decides, and one that failed on the way, such as on a lost
  connection, switches the room's queue off until the account switches
  it on again by itself (D320); nothing after either goes out meanwhile.
  The request may be of a message no panel shows: an edited message
  already shows the edit, a deleted one is not drawn, and a thread or an
  older message may not be open. So the account follows its whole send
  queue (`kyubi-matrix::account::held`), and while something holds a
  room back, a bar over the composer of each timeline and thread of that
  room names it and the reason, with a button for each way out. A row
  whose edit or deletion waits or failed says so too, as an icon and in
  its label.
- **Whether the account tries again by itself** is said too. What failed
  on the way goes again with D320's delays, and the bar, in the warning
  colour, says that Kyubi keeps trying; "Send again" is then for not
  waiting. What was refused is sent again only when the user asks.
- **Which request** it is, is the core's (ME-10): the one refused for
  good, or, with the queue off, the one that failed last. The SDK's list
  is not in sending order where a file is being uploaded, so the first
  of the list may be a message that never failed. Where it is not known,
  the bar offers to send again and nothing else.
- **What an earlier run left refused** is looked at when its room or one
  of its threads is opened. The SDK gives out a room's queue only by
  starting it, so looking at every room when the account starts would
  send what else waits there before the room list is complete, which
  D320 waits for. Opening the room starts its queue in any case. What
  failed on the way in an earlier run goes out by D320, and is said if
  it fails again.
- **Not said: a homeserver that answers a deletion with a fault of its
  own** (5xx or 429). The SDK repeats a redaction for up to 15 minutes
  before it calls it failed, and the room's other sends wait as
  "sending" meanwhile (B208; said since D794).
- **Send again** repeats that request and switches the room's queue on.
  It is a send, so it takes the send-as permit and asks where
  `composer.confirm_send` asks. A request whose connection was lost may
  have arrived: it goes out under the same transaction ID, by which the
  homeserver knows it again.
- **Give up** drops it and switches the queue on, so that what was
  written after it goes out. An edit, a deletion, a reaction or a vote
  is dropped at once and without a question, since the message stays as
  everybody else has it; a message is taken back after the question
  every deletion asks. What had arrived before the connection was lost
  stays with the homeserver, and the next sync shows it.
- **Taken back another way**, by deleting its message or pressing its
  reaction again, what failed switches the queue on as well. Taking back
  something that only waited does not: the other request keeps the delay
  D320 gave it.
- **Deleting a message drops its waiting edits first.** The SDK forgets
  them once the message is shown as deleted, and a refused one would
  hold the deletion back for good.
- **Keys**: `g a` ("again") and `g x`, in a timeline and in a thread;
  also in the message's menu and the palette (**proposed**). `shift-r`
  marks a thread read, so it was not free.
- **A reason for a deletion.** The question before deleting somebody
  else's message has an optional field for a reason, which takes the
  keys: `enter` deletes with or without one. A redaction's reason is
  never encrypted, in an encrypted room either, so the question says
  that the room's members and servers can read it. No field is shown for
  the account's own messages (**proposed**). The reason is not logged,
  and a snapshot gives its length alone.

Reason: a refused request that nobody sees keeps every later message
from going out, which looks like a client that stopped sending. The SDK
offers both ways out (`SendHandle::unwedge`, `SendHandle::abort`), and
only the user can say which is meant. The first version of this record's
code, never landed, read the failures off the rows a panel had loaded; a
review found that a room could still be held back without a word.

### D252. A message is forwarded into the other room's composer, and the user sends it (accepted; the choices listed as proposed are proposed)

Built on 2026-12-22. The design had promised it since the picker rule of
[Never sending from the wrong account](accounts-and-crypto.md#never-sending-from-the-wrong-account).

- **Nothing is sent by forwarding.** `timeline::Forward` asks for a
  room, opens it, and puts the message there: a text into the composer,
  a file into the attachment review. The user reads it, changes it and
  sends it as any other message, so the send-as check, "ask before
  sending", the metadata report of a picture and the choice of Markdown
  apply as they always do. Forwarding to the wrong room costs a deleted
  draft (**proposed**; other clients send at once).
- **Any room of any account in the window.** The quick switcher's list
  ([D370](#decision-records)) asks, with the rooms alone: no spaces,
  views or invitations. Where the window has several accounts each entry
  carries the account's marker, and the room opens in a panel of that
  account, whose composer names it.
- **Nothing in the copy names where it came from:** no sender, no room,
  no link, no "forwarded" mark, and no such key in the event. A room's
  members would otherwise learn which other rooms the account is in. An
  emote becomes an ordinary text, since `/me` would say it of the
  forwarder (**proposed**).
- **What is forwarded** is the core's (ME-11,
  [verification.md §93](verification.md#93-message-edits-and-deletions)):
  a message with a file goes as the file, with its caption where it has
  one and never with its file name as one; any other message as its
  text. Polls, stickers, state events and undecryptable messages are not
  forwarded.
- **A file is fetched by the account that shows it and uploaded anew by
  the account that sends it,** with new keys where the room is
  encrypted. Reusing the address or the key would tie the copy to the
  original for both homeservers. The bytes are the same, so whoever has
  both files can still tell.
- **A message that another local account's key opened** (D46) is not
  forwarded from this account's panel. The refusal says to forward it
  from the panel of an account that read it itself. The pool gives such
  a row its text alone: whether that is a file's name, or holds a
  spoiler, is not known, and a guess could show in clear what the sender
  hid. `key_pool.confirm = allow` does not lift this, since it answers
  another question. This replaces the confirmation that
  accounts-and-crypto.md proposed beyond D46. The core keeps
  `RowAction::Forward`, whose rule (KS-24, KS-41) is unchanged, and
  nothing in the shell asks it.
- **A message that hides something** goes as text that hides it again,
  or not at all. Whether it can depends on whether the other room's
  composer reads Markdown, which is a setting of that room, read when
  the room is opened. So a text for a room that was not open yet waits
  until the setting is there, and the status line says so. A caption is
  sent as typed, whatever the setting, so a caption that hides something
  is refused, and its file with it: sending the file without the words
  would leave them out unsaid. A draft that would undo the hiding, such
  as one with an unclosed code block, refuses the text as well.
- **It goes behind a draft,** after an empty line, and replaces nothing.
  A text that begins the draft with a `/` gets a second one, which a
  send takes off again (SL-2), or it would run as a command. An open
  edit or a message still on its way refuses a text, and another open
  review refuses a file; the status line names which, the edit first
  (ME-12).
- **The row is read when the room is chosen,** so a message deleted or
  edited while the list was open is refused or taken as it is then.
- **Keys**: `g f` on a selected message, in a timeline, a thread and an
  event panel; "Forward" in the message's menu and in the palette
  (**proposed**).

Not built: several messages at once, several rooms at once
([D230](#decision-records) sends one *new* message to several), and a
copy that says who wrote the original.

Reason: a forward is the send in which the room and the account are both
easiest to get wrong, and it moves words their writer meant for one room
into another. Having it wait in the composer shows both before anything
leaves.

### D267. A reaction says who sent it, beside its emoji drawn large (accepted; the choices listed as proposed are proposed)

Decided on 2026-12-22 at the owner's request: pointing at a reaction
under a message shows its emoji larger, and who reacted.

- **The tooltip** has the emoji at 44 design pixels, four times its size
  in the reaction. A reaction that is words is drawn as text that wraps,
  in full, where the reaction under the message cuts it off. Beside it
  stands a line for each person: "You" first where the account reacted,
  then the others in the order their reactions came, each by display
  name and user ID (D123). Past twenty people, and for anybody whose
  name is not read yet, it ends with a count, so that names and count
  always add up to the number on the reaction (**proposed**).
- **By key.** `timeline::ShowReactions` (`g +`, "Who reacted" in the
  message's menu, and the palette) shows the same for the selected
  message in a card under the rows: every reaction at once, each of the
  first nine with the digit that adds it or takes it back. The card
  takes no keys from the rows: it follows the selection, `pagedown` and
  `pageup` scroll it, and `escape` or the same command closes it
  (**proposed**). On the selected message the tooltip names that digit
  too.
- **For screen readers** each reaction's label names the people by
  display name alone, never by user ID (D92).
- **Nothing is asked and nothing is sent.** The SDK already holds who
  sent each reaction; their names come from the account's own store, as
  the readers' do (D185), and change with it.

Reason: the owner's request. The card is there because the keyboard must
reach what hovering shows (D200), and one card for all reactions needs
one command where a tooltip for each would need a way to walk them.

### D280. Invitations and leaving a room: where they are offered and what each step may send (accepted; the choices listed as proposed are proposed)

Until 2026-12-22 the window listed an invitation as a room like any
other, opened an empty timeline for it, and had no way to answer it. A
room could not be left at all, only a space, from its browser.

- **One rule in the core.** What an account may do about its membership
  of a room, and what each ask leads to, is `kyubi_core::membership`
  ([verification.md §95](verification.md#95-joining-and-leaving-a-room)).
  There are four asks: accept an invitation, decline one, leave a joined
  room, and withdraw a request to join. An ask that does not fit the
  account's membership at the moment it is carried out is refused, so a
  button drawn before a sync came in cannot join or leave the wrong way
  round.
- **An invited room's panel is its invitation.** It shows the room's
  avatar, name, address and topic, who invited the account and their
  reason, the account it is for in bold, and buttons that accept and
  decline. No timeline is opened and there is no composer until the
  account has joined, and then the same panel shows the timeline. The
  avatar keeps to the media rules ([D190](#decision-records), EG-24):
  unless the user lets every picture load, the picture of a stranger's
  invitation is not fetched, and a letter stands in its place.
- **Accepting goes through the account's own join**
  (`kyubi_matrix::account::membership::join`, which `Command::Join`
  calls too), which takes the history bundle the inviter shared (D46)
  and marks a direct chat. It is done by the invited account alone and
  never retried as another.
- **An ask ends.** The SDK repeats a join or a leave for up to 15
  minutes while a homeserver answers with a fault of its own. Kyubi
  gives up after two minutes and says that it does not know what came of
  it, so a server that recovers does not act on an ask long given up.
- **An answer goes to the invitation the user chose.** The navigator's
  selection is a place in its list. When another entry has moved there
  since the user chose, accepting, declining and withdrawing are refused
  once and say so. Leaving asks first, by the room's name.
- **Declining asks nothing** (**proposed**): it is one click or key, as
  in other clients. Being invited again undoes it.
- **Leaving a room asks first**, always, and says what is lost: a room
  that only takes invited people cannot be entered again without a new
  invitation, and a room whose last owner leaves has none. A space's
  "Leave" opens its browser's leave question, which lists its rooms.
- **Invitations to spaces are listed too** (RL-24). A space the account
  has not joined is a row on the Rooms tab, since it has no tab of its
  own and no list was showing it.
- **Leaving closes the room's panels** in that account (**proposed**),
  as nothing in them can be used. They stay in the list of closed
  panels.

Whether an invitation raises a notification is
[Q580](open-questions.md#for-the-user).

Reason: the four asks differ in one word and in what they undo, which is
where a wrong branch would send something that cannot be taken back; so
the branch is a verified function and the buttons only name an ask.

### D281. Kyubi leaves exactly the room it was asked to leave (accepted)

matrix-sdk 0.20.1's `Room::leave` also leaves every earlier version of
the room the account is in. It finds them by following `predecessor` in
`m.room.create`, and checks nothing: not that the other room has a
tombstone pointing back, nor that the chain ends. The creator of a room
writes that field, so one leave can end memberships the user was not
asked about, or never end (B220).

- **Kyubi calls the SDK's `leave` only for a room whose create event it
  holds and that names no predecessor.** For any other room it sends the
  one `/leave` request itself, and the next sync brings the new
  membership. The core chooses between the two and gives a permit that
  names the room (JL-4).
- Leaving a space with its rooms goes through the same step, room by
  room, instead of the SDK's `LeaveSpaceHandle::leave`.
- An upgraded room's earlier version stays joined when the newer one is
  left, and is left on its own from its own row.

Reason: a request that ends a membership may name only the room the user
saw in the question. Reported upstream: by the owner, as told on
2026-12-25; `TODO.md` has the item for the answer.

### D282. An invitation says what this device knows of its sender (accepted; the choices listed as proposed are proposed; *One account* superseded by D283 on 2026-12-26)

The owner asked on 2026-12-23 for an invitation to show what helps to
judge who sent it. Its page named the sender and their reason, and
nothing said whether the two had ever met.

- **What the page shows**, beside what D280 lists: whether the user has
  verified the sender, or did before the sender's identity changed; the
  rooms and the spaces the account shares with them; and whether the
  room is encrypted. Kyubi states these and gives no verdict of its own.
- **All of it is on this device already**: in the invitation's own state
  events and in the account's store. Showing an invitation sends no
  request for it, since one could tell the sender's server that somebody
  looks at the invitation. The pictures alone may be fetched, and keep
  to the media rules, as D280 says. The members of a room the account
  has yet to join are never asked for either, though the SDK would where
  the invitation says that the room's history can be read (B224). What
  is shown is read again when the account's rooms change or somebody's
  identity does.
- **The sender's profile is one press away** ("Show profile", `u`). It
  opens the person panel (D440, D441), and that is the user's own press,
  so the panel may ask the homeserver.
- **What is not known is said as such.** The store knows only the
  members the account has met, so where it knows of no shared room the
  page says that this device knows of none, never that there is none,
  and that opening the profile asks the server. That is common: a server
  sends only the members who spoke lately, until a room's member list is
  read. An invitation that does not mention encryption says so, and does
  not say that the room is not encrypted: servers should send that event
  along, and need not.
- **A room anybody can join proves little**, since a stranger can join
  it for this very purpose. So a public room is marked "Anyone can
  join", and the rooms that take only people somebody let in (`invite`,
  `private`, `knock`) come first, so a list that is cut keeps them. A
  room that takes the members of another one comes with the public ones,
  since the other may take anybody, and so does a room whose rule the
  account does not know; neither is marked. Five rooms and five spaces
  are listed, with how many there are in all (**proposed**).
- **What the sender wrote is not trusted.** Names, topic and reason are
  drawn as plain text and cut: a name at 100 characters and one line, a
  topic and a reason at 500 characters and 8 lines, and a reason in a
  list at 120 characters and one line (**proposed**). The sender's user
  ID and the room's address are never cut, and the ID stands on the page
  whatever they call themselves.
- **One account** looks: the invited one. Rooms shared with the
  profile's other accounts come with D442's list.

The core cuts the texts and picks the rooms
([verification.md §95](verification.md#95-joining-and-leaving-a-room),
JL-8 to JL-10).

Reason: an invitation is the one thing a stranger can put before the
user unasked, and everything on it is theirs to write. What the account
itself knows of the sender is not.

### D283. An invitation's page looks through every account of its profile (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the rooms and the spaces shared with
the sender on an invitation, and in the person panel for those of every
account of the profile (D442). This record brings the two together and
replaces D282's *One account*. The rest of D282 stands.

- **The page lists what the person panel would**: the rooms and spaces
  any account of the profile shares with the sender, each once. Where
  the profile has several accounts, each row has a badge for each one in
  it, and the page never uses or hints at an account of another profile
  (D134).
- **It still asks nobody.** The page has the sender followed as a panel
  that came back with its window does (D441): each account reads its own
  store. Only opening the sender's profile asks the homeservers, each
  account in its turn, and it does so each time it is opened. What they
  answer then stands on the page too, and is dropped once neither the
  page nor a person panel shows them. To know what its homeserver can be
  asked, the invited account may renew that server's `/versions` answer,
  a request that names nobody.
- **It says how much is known.** "This device knows of no room or space
  you share with them" stands there only once every account it looks
  through has read its store. A paused account reads nothing, so the
  page then says that one of the accounts has not been read, and the
  person panel does too.
- **Whether anybody can join a room**, and so its place in the list, is
  taken from the account the room's name is taken from: the invited one
  where it is in the room.
- **A row is not a button** (**proposed**). The page is there to answer
  the invitation, and the sender's profile, one key away, opens rooms.
- **A list of invitations counts for the invited account alone**
  (**proposed**). To follow the sender of each would have every account
  read all its rooms again for each of them whenever one changes, and a
  stranger can send any number. The list therefore says "This account
  knows of no room in common".

Reason: somebody the user knows from one account often writes to
another, and a page that then says "no room in common" makes a friend
look like a stranger.

### D290. What a re-encoded picture is written with (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for the unbuilt parts of the design to be
built, with reversible choices made without asking and changed later
where they are not liked. Until then a JPEG, PNG, WebP or GIF picture
could not be sent under the default settings, because the re-encode of
D85 waited on Q305 and Q306. This record answers both, and what the
re-encode raised besides.

- **What counts as transparent** (Q305 (1) and (2), **proposed**). As
  AT-32 is specified: a pixel whose alpha, in the eight bits it is
  written with, is below 255, looked at after the resize.
- **Colours nobody can see are not sent** (Q305 (3), **proposed**). A
  pixel of alpha 0 is written as transparent black. A lossless WebP
  would otherwise carry what an image editor left under an erased area,
  such as a face or a name that was rubbed out, and nothing on the
  user's screen would show it. A partly transparent pixel keeps its
  colour, since that colour is seen. Original quality keeps the encoded
  picture, so it keeps such colours too, and so does an animation, which
  is stripped and not written again.
- **An attachment setting that cannot be read stops the attachment**
  (Q306, **proposed**). `privacy.attachments.jpeg_quality` and
  `.max_dimension` are read for the room with the other attachment
  settings, in one lookup, and any one of them that cannot be read stops
  the preparation, as it did for the other five. No default takes its
  place.
- **A kept name says the format that is sent** (**proposed**). D85 makes
  a JPEG of an opaque PNG, so a kept `screenshot.png` would name JPEG
  bytes. When a picture was re-encoded and the user keeps its name, an
  extension of an image format is replaced by the one of the format
  written, unless it already names that format (`.jpeg` stays), and a
  name without one gets it added. Neutral names are not affected.
- **Kyubi's own output passes the check a stranger's file does.** The
  encoder's bytes go through the keep list of their format, which drops
  the JFIF header `image` writes (D80), and are parsed again by the
  independent parser. The send permit reads that parse, so an encoder
  that began to write metadata would be caught and not sent.
- **A picture shrinks in premultiplied alpha**, as avatars do since
  D143, so a transparent edge keeps its colour.
- **The size and dimensions are declared.** `info` of a sent picture has
  `size`, `w` and `h`, measured from the bytes that are uploaded, never
  from the original. They are ordinary fields of the specification and
  tell a receiver nothing the file does not.

The core decides which samples are cleared, whether a pixel is
transparent and what a kept name becomes
(`kyubi-core::attachment::written`, verification.md section 96); the
shell decodes, resizes, encodes and measures.

- **The dialog says what it does not show** (**proposed**). The picture
  in the review dialog is one still of an animation, and there is none
  of a picture over the preview's bounds (8192 pixels a side, or 192 MiB
  decoded). Both can be sent, and a line in the dialog says so.

Reason: the refusal protected against sending what the user cannot see.
Each choice above keeps that: what goes out is on the screen or named
there, and what cannot be checked is not sent.

### D300. A received file is saved through the system's dialog, under a name whose extension its content allows (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for the unbuilt parts of the design to be
built, with reversible choices made without asking. Until this record
nothing received could be taken out of kyubi. This builds
[plans/media.md](plans/media.md) §3 and the
[saved files](privacy-and-security.md#saved-files) rules.

- **One action.** `media::Save` (`s` or `secondary-s` on a selected
  message, the button on its attachment, its context menu, and the same
  in the media viewer) saves the file of an image, video, audio or file
  message.
- **Fetched first, then asked.** The account's actor fetches the file
  and decrypts it, and only then does the system's save dialog open,
  since the name it offers depends on what the file is. Until then the
  message says that its file is being fetched, and the same button gives
  it up. A dialog every time, with no default folder and no setting for
  one (**proposed**, [Q353](open-questions.md#for-the-user)); it opens
  in the folder last saved to while kyubi runs, and in the user's
  downloads folder before that.
- **The name.** `kyubi_core::attachment::saved_name`, from the type
  sniffed from the bytes and the name the event carries. It changes here
  (**proposed**; it answers [Q335](open-questions.md#for-the-user) (a)
  and (b) for now). A name keeps its extension where that is one the
  sniffed type is known by: `photo.jpeg` for a JPEG, `report.docx` for a
  ZIP archive, `notes.md` for text. Any other name gets the type's own
  extension after it. For a type kyubi does not know, the name keeps an
  extension from a fixed list of documents, archives, media and other
  data that opening does not run, and gets `.bin` after it otherwise:
  `setup.exe.bin`, `photo.jpg.scr.bin`. A name that begins with a full
  stop always gets one more (`.bashrc.bin`, `.tmux.conf.txt`), since a
  program reads such a file by its name without anyone opening it. The
  lists, and what was left off them and why, are at AT-34 to AT-36 of
  [verification.md §17](verification.md#17-attachment-decisions). Web
  pages, SVG images, scripts and disk images are not on the lists: a
  browser runs what the first two hold, and mounting the last loses the
  mark below. The user may type any name in the dialog. The characters
  `< > " | ? *`, which Windows refuses, become `_` too. On macOS a name
  such as `page.html.h` is offered as `page_html.h`: GPUI 0.3.0 would
  take its last extension off after the dialog.
- **From the internet.** On Windows a saved file gets a
  `Zone.Identifier` stream with `ZoneId=3` and nothing else, and on
  macOS the quarantine attribute with no address in it, so the system
  still warns before it runs one (**proposed**, Q353). Neither names the
  server or the sender. A file system that cannot hold the mark still
  gets the file, and the status line says that it carries none. Linux
  has no such mark.
- **Written whole or not at all.** The bytes go to a new file beside the
  chosen one, are marked there, and take its name last, so a failed save
  leaves an earlier file as it was. A file is replaced only when it was
  there as the dialog answered, since only then did the dialog ask;
  whether it asks is the system's (on Linux the desktop's portal). When
  kyubi quits, what is half written is removed. A crash leaves it, as
  `kyubi-<numbers>.part`.
- **Once asked for, saved.** Deleting the message or removing the
  account does not stop a save whose file has been fetched. A window
  saves at most eight files at once, since each is held in memory
  (**proposed**).
- **Nothing kept.** kyubi remembers no saved path, writes none to a log,
  and puts none in a snapshot. What was fetched to be saved is not added
  to the media cache.
- **No limit of size, and half an hour.** The user asked for the file,
  so neither a declared nor a true size refuses it; the homeserver's own
  limit is the bound. The SDK holds the whole body in memory
  ([Q355](open-questions.md#for-the-user)).
- **Egress (D16).** No new host and no new kind of request: inventory
  row 3, on a click. The file is fetched by the panel's account alone,
  through its own route. Row 27 is what the system or another program
  does with the file afterwards.

Not built: opening a saved file with its default program, a list of
transfers ([background tasks](plans/background-tasks-view.md)), and
keeping saved files out of Windows' recent documents, for which GPUI's
dialog has no switch.

Reason: a name taken from the sender decides on the user's machine what
opens a file. The rule before this one kept every unknown extension,
`.scr` included, and turned `report.docx` into `report.docx.zip`. A list
of what is let through fails safe where a list of what is refused does
not, and the dialog lets the user overrule it.

### D301. The media viewer is an overlay over the window that shows one image of a timeline (accepted; the choices listed as proposed are proposed)

This builds [plans/media.md](plans/media.md) §6 for images, for the same
request as D300.

- **Opening it.** A click on an image, `o` on its message, or
  *Open image* in its context menu (`media::Open`), in a timeline, a
  thread and an event panel. `o` on a message with another file saves it
  (D300), and on any other message opens its first link, as it did; the
  core says which (RF-7). `enter` does the same in the vim-like and
  standard presets. In the `kyubi` preset it stays *Reply* (D101).
- **An overlay, not a panel.** It covers the window and has the keys
  until it closes; nothing under it moves, no tab opens, and the panel
  it was opened from has the focus again afterwards.
- **What it steps through.** The images the panel has loaded, in its
  order: `h` and `l`, the arrows, and buttons at the sides. At either
  end it stays. It does not fetch older history (**proposed**).
- **What it fetches.** The whole image, as the user's own wish, up to 64
  MiB (`kyubi_core::received::image_fetch`; the limit is Q355's), when
  it is shown and not before: neighbours are not fetched ahead, which
  would tell a server of images nobody looked at. The preview stands in
  meanwhile. The actor decodes it under the previews' limits and hands
  over at most 4096 pixels a side (**proposed**): a larger photo is
  shown shrunk, and saved whole. Scales count the pixels handed over.
- **Size.** It opens fitted to the window and never enlarged. `+`, `-`
  and the wheel step through fixed sizes, the wheel round the pointer;
  `0` fits, `1` shows one image pixel for each device pixel, and a click
  on the image goes between the two. A larger image is moved by
  dragging, or with `shift` and `h`, `j`, `k`, `l` or the arrows, and
  never leaves the window.
- **Closing it.** `escape`, `q`, the close button, or a click beside the
  image. It closes by itself when its message or account is gone, and
  when the palette opens or the focus goes to anything it covers, since
  what has the keys must be what is on top. Hint mode and a menu's key
  are refused under it.
- **Who sent it** stands at the top: the sender and the time, as the
  message has them, with the file's name; and the caption at the bottom.
- **One image in memory.** The viewer keeps the pixels of the one it
  shows, and drops them when it steps or closes.

Not built: video, animation, a room's whole media, and a list of
thumbnails.

Reason: an overlay is what a newcomer expects of a click on a picture
and costs a power user no layout (D200's intent). Fetching only what is
looked at keeps the request pattern to what the user did.

### D302. A saved name begins with no space and holds no percent sign (accepted)

An addition to D300's rule for the name, made on 2026-12-22 after the
audit of AT-36 doubted what Windows' save dialog does with a name.
Tested that day on Windows Server 2025 with .NET's `SaveFileDialog`,
which opens the same system dialog as GPUI does; GPUI's own call was not
run.

- **Spaces at the start are left out** (AT-40). The dialog drops them,
  so `.yarnrc.yml` behind a space came back as `.yarnrc.yml`, the name
  of a settings file that D300 never lets stay, and `NUL.txt` behind one
  as a device's name on older Windows. Other blank characters came back
  as they were and stay.
- **`%` becomes `_`** (AT-41). The dialog puts in the values of
  environment variables: `%APPDATA%.txt` came back as `Roaming.txt` in
  the folder above, so a sender could choose the folder, and
  `a%OS%b.txt` as `aWindows_NTb.txt`. Firefox replaces the character for
  the same reason.
- **On every system,** as D300 does with the characters Windows refuses,
  so that one file has one name. The cost is that `100%.txt` is offered
  as `100_.txt`.

Reason: D300 decides over the name it offers, so what a dialog changes
in it afterwards goes round every rule there.

### D303. The media viewer answers the message of its image, with the timeline's keys (accepted; the choices listed as proposed are proposed; the `vim-like` preset's `r` and `shift-r` superseded by D563 on 2026-12-23)

The owner asked for quick ways to reply and react from the viewer
(2026-12-23). This changes D301's keys and nothing else of it.

- **On the message shown.** Reply, react and the emoji picker act on the
  message of the image in view, which need not be the one selected under
  the viewer. They are the timeline's actions (`timeline::Reply`,
  `timeline::React`, `timeline::PickReaction`), so a pooled message, a
  room that is only read and `composer.confirm_send` are handled as
  there.
- **Reply** closes the viewer, selects the message and goes to the
  composer. In a thread panel it goes to the thread's.
- **A reaction** leaves the viewer open. Where it has to be confirmed,
  the viewer closes, since the question stands in the panel under it.
- **Under the image** stand *Reply*, the message's reactions, a button
  for each quick reaction it does not have (thumbs up, a heart, thumbs
  down), and *React*, which opens the emoji picker over the viewer.
- **The timeline's keys.** In the `kyubi` preset `enter` replies, `r`
  opens the picker, and `l`, `h` and `d` are the quick reactions (D101).
  There the arrows alone step through the images, and `z` goes between
  the fitted and the actual size, as `enter` did (**proposed**). The
  vim-like preset keeps `h`, `l` and `enter` as they were; `r` replies
  and `shift-r` picks, as `+` is for the zoom (**proposed**). `f5` alone
  fetches a failed image again.
- **Not there:** a profile picture has no message, an event panel has no
  composer, and a thread panel's messages take no reactions anywhere
  yet, so each lacks what it cannot do. (Since D614 a thread panel's
  messages take reactions.)

### D304. A disk with no room for the internet mark is no reason to warn (accepted)

Every save to some disks ended in a warning that the file could not be
marked as coming from the internet (2026-12-25). It had been D300's
**proposed** choice to say so. This supersedes that sentence and leaves
the rest of D300.

- **Why it comes.** On Windows the mark is a named stream of the file.
  NTFS keeps those. exFAT, many network shares and other mounted file
  systems need not. Checked 2026-12-25 on a CI runner: on an exFAT disk
  the file is written and its mark is refused, where NTFS takes both.
- **The rule.** Where the file system says that it holds no named
  streams, or refuses the stream's name, the file is saved and the
  status line says "File saved", as on Linux. Nobody can act on more: it
  is so for every file on that disk. Chromium lets a download go on in
  silence too when it cannot mark it
  ([base_file.cc](https://chromium.googlesource.com/chromium/src/+/ca82da4b11/components/download/internal/common/base_file.cc),
  read 2026-12-25). What protects such a file is its name, which never
  ends in what a system runs unless the user types it (AT-34 to AT-36).
  What is lost is Office's Protected View for a document there.
- **What is still said.** A file system that could have held the mark
  and did not is unexpected, and the status line says that the file is
  not marked.
- **In the log** `account.file_saved` tells the two apart as
  `no_room_for_mark` and `unmarked`, and has the system's error number
  in `code`, which was thrown away until now.

### D310. An account is added over the network policy its user chose, and an add that fails leaves nothing behind (accepted; the choices listed as proposed are proposed)

The form for a new account added `direct` accounts by password alone.
The design asked for the policy first
([accounts-and-crypto.md](accounts-and-crypto.md#adding-an-account)),
and the owner asked on 2026-12-22 for what the design documents promise
to be built.

- **The connection is in the form, and holds from the first request.**
  The form offers the policies `policy_check` allows (NP-1 to NP-8) and
  asks for the proxy's or the user's own Tor's address. Server
  discovery, the login and everything after it take that route. Nothing
  is sent before the form is submitted, and a route that fails ends the
  add (D6).
- **What is preselected.** `network.default_policy` where it is allowed,
  and what D6 and NP-5 say where it is not. The setting may be set on a
  profile, since a profile for one purpose tends to connect one way.
- **An add can be stopped.** Before a login is sent, a stop ends the add
  at once. After that the server's answer is waited for, because it may
  be a new device (AA-1).
- **An add that fails is undone.** Its device is signed out, its
  registry entry, stores and store key are removed, and the form says
  when a device may be left on the server (AA-2, AA-3). Once the account
  may have published its cross-signing identity, it is kept instead: its
  store may hold the only private keys of that identity.
- **One login request is sent, once.** matrix-sdk's `LoginBuilder` tries
  up to three times and reports the last answer, so a refusal would not
  say that no device was made (checked in 0.20.1).
- **A user who is already here is warned about** (**proposed**): the
  form says so as the user ID is typed, and that another login adds a
  second device (AA-5, AA-6). The login stays possible.
- **Warnings beside the address** (**proposed**): that the system
  resolver learns a proxy's name, and that the hop to a proxy on another
  machine is not encrypted (AA-9).

Reason: a policy chosen after the login would leave the login itself on
the wrong route, where the server has already seen the user's address.

### D311. OAuth is a fallback that asks first, and the user chooses the browser (accepted; the choices listed as proposed are proposed)

The Matrix specification asks an OAuth client for a `client_uri`, a page
about it (v1.19). Whatever kyubi puts there names kyubi, which is what
D23 avoids. The owner decided on 2026-12-22 to build OAuth logins all
the same, with a page on GitHub Pages, a warning, and control over the
browser the login page opens in.

- **How much it reveals.** The `client_uri` goes to the server's
  operator and stands on its consent page and in its list of clients and
  sessions, for as long as the session lives. Few people run kyubi, so
  on most servers it picks out one person, and two accounts of that
  person on one server are the only two that say it. No proxy and no Tor
  circuit hides it. It is worse than a User-Agent, which every client on
  the SDK shares.
- **The order.** The form's first button is the password. The button for
  the browser takes the server's single sign-on wherever it is offered,
  which registers nothing and so does not name kyubi. OAuth is taken
  only where it is the only browser login the server offers, and only
  after the user agreed to it (AA-11).
- **The question** says that the server's operator will learn that the
  user runs Kyubi, and that a password login, where the server has one,
  does not tell them. The agreement holds for this server and user as
  typed, and is dropped when either changes. Until it is given, no
  registration is sent.
- **Every login that registers a client falls under this**, QR login and
  the device grant included, neither of which is built.
- **What is registered** is the same from every install: the page's
  address `https://tod-reynard.github.io/kyubi/`, the redirect
  `http://127.0.0.1/callback`, `application_type` `native`, the two
  grant types and no client authentication. There is no `client_name`
  and no `logo_uri`.
- **The page** (`site/index.html`, published by
  `.github/workflows/pages.yml`) says what Kyubi is and links to its
  source. It loads nothing and runs no script. Kyubi never fetches it. A
  person who follows the link from the consent page is seen by GitHub.
- **The user chooses the browser.** The address of the login page can be
  copied into any browser, and the address that browser ends at can be
  pasted back, so the login also ends where the redirect to this
  computer does not work, as in Tor Browser (Q36). Under `direct` a
  button opens the system's browser. Under `proxy` it does so after a
  warning that the browser does not use the proxy. Under a Tor policy,
  or with `network.require_tor` on, there is no such button (AA-7,
  AA-8).
- **The listener** for the redirect is on `127.0.0.1` only, on a port of
  its own, and only while the form waits. It is kyubi's own
  (`kyubi_net::LoopbackListener`) and keeps its port from before the
  page is asked for until the answer is there. matrix-sdk's gives its
  port up after one request, which any user of the computer can send,
  and whoever takes the port then gets the login token. For OAuth it
  takes an answer only with this login's `state`. Single sign-on has no
  such value in the specification, so another program on this computer,
  or a page that knows the port, could hand kyubi a login token of its
  own choosing. A user ID typed in full guards against that: another
  user's login adds no account (D96). This is accepted, as in
  matrix-sdk's own `login_sso`.
- **The device's name after OAuth** may be made by the server from the
  browser. D23 asks to clear it where the server allows. That is not
  built ([Q12](open-questions.md#settled-by-a-test-or-prototype)).

Not chosen: leaving OAuth out, which leaves servers without a password
login closed to kyubi; and naming another client's page, which would be
a false statement to the server.

### D312. The app starts one Tor helper when an account needs it (accepted; the choices listed as proposed are proposed)

The supervisor for `kyubi-tor` was built in M4 and nothing in the app
started it.

- **Started by need.** The first account or login under `tor` starts the
  helper, once the core admitted that account, so an app without `tor`
  accounts never starts Tor (RS-9). Under Tails and Whonix the policy is
  refused before that (NP-5).
- **It stops a while after the last one** (**proposed**: a minute), so
  that a login that failed and is tried again finds Tor connected.
- **A login opens its gate at once.** The user has just asked for it.
  Accounts restored at start keep their random delays, bounded by
  `privacy.timing.startup_delay_max_secs` (D11, TM-10).
- **What it is given.** `network.tor.bridges` (application scope,
  restricted). `network.tor.transports` is not registered yet, so
  bridges that need a pluggable transport do not work.
- **The user sees it.** The form shows how far Tor is, and that it seems
  blocked where it does. Once Tor has given up, "Restart Tor"
  (`tor::Restart`) is in the palette; until then it starts again by
  itself (RS-2, RS-3).

Reason: an app that starts Tor for people who do not use it gives every
one of them a connection to the Tor network that an observer can see.

### D320. What the send queue kept goes again when the account's sync steps into `Syncing`, or after its own growing delay (proposed)

Chosen on 2026-12-22 for bug B39 ([bug-ledger.md](bug-ledger.md)), where
a message sent during an outage stayed unsent for the rest of the run.
On an error it calls recoverable, matrix-sdk 0.20.1 switches the room's
send queue off, keeps the request and leaves switching it on again to
the caller (`send_queue/mod.rs`, the sending task's `Err` branch and the
module docs, read 2026-12-22 in the locked registry source). Requests
that an earlier run left in the store also wait until someone opens
their room's queue or calls `SendQueue::set_enabled(true)`. The
account's actor now makes that one call, which covers both, at times
`kyubi-core` decides:

- **At each step into `Syncing`**, from any other state: the first of a
  run, and each return from `Offline` or `Error`. A return from those
  two only a sync response makes (AS-16, D107), so what an outage held
  goes as soon as the server has answered. The first step of a run, and
  a Tor account's after its bridge restarts, follows the sync service's
  start, before any response (AS-5). The first one waits for the room
  list, as below; the other costs at most one more failed attempt for
  each room.
- **After a delay, for a send that failed while the server can still
  take one.** A sending request can fail alone, and one in flight when
  the network went can fail after sync is back; no step into `Syncing`
  follows either. So a recoverable send error arms a timer, with D107's
  window for the number of timers armed since a request was last sent:
  1–2 s, doubling up to 30–60 s. When it ends the queue is switched on
  if the account is `Syncing` or `Error` then. `Error` counts because
  the server still accepts the account's token and may take sends while
  its sync fails. In any other state nothing is sent, and the next step
  into `Syncing` covers it. A step into `Error` itself asks for nothing,
  so a message whose timer ended while the account was offline waits for
  the step into `Syncing` even where the account turns from `Offline` to
  `Error`. That is accepted: `Error` says that the server answers badly.
- **Not before the room list is complete once in the run** (D110's
  signal). A switch asked for earlier waits for that moment. What an
  earlier run left would otherwise go out by the store's last word on
  its room, in plain text into a room that was encrypted since, or by an
  old list of members. Two limits are accepted. The SDK sends a room's
  kept messages by itself when the room is opened, which is not held
  back. And where no room is missing, the signal can come with the run's
  second response, while the responses until then hold the news of the
  hundred or so most recently active rooms, not of every room.
- **One timer at a time.** One outage makes every room with a waiting
  message report its own error. An error heard while a timer runs
  changes neither the timer nor the count, since that timer's end tries
  every room again. Otherwise six rooms failing together would read as
  six failures in a row, and a report from a slow room would put the
  retry off again.
- **The state is read when the call is made**, for a step as for a
  timer, so an account paused or signed out in between sends nothing.
- **An error that is not recoverable arms nothing.** The SDK marks that
  request as wedged; sending it again is the user's choice.
- A request that was sent sets the count of failures back to none. Error
  or update reports the actor missed (a lagged channel) count as one
  recoverable error, so that nothing kept is forgotten.

Each delay comes from a seed drawn for that account and that delay
alone, and each account's step into `Syncing` follows its own server's
response, so accounts that lose one network together do not send again
together (D11). The call goes through the account's own `Client`: it
builds nothing and changes no route (D6). A signed-out, paused, stopped,
locked or unsupported account, and a Tor account that waits for its
bridge, is neither `Syncing` nor `Error`, so nothing of it is sent
again. What a server's own `retry_after` should change is open
([Q621](open-questions.md#for-the-user)).

Reason: the SDK asks its caller to do this, and the sync's state is the
best sign the account already has that its server answers. Retrying on
the state alone would leave a message unsent for good when only the send
failed. Never giving up is D107's choice, for the same reason.

### D321. A notification's body is escaped where the desktop reads it as markup (proposed)

Chosen on 2026-12-22 for audit finding M-1. The Desktop Notifications
specification lets a notification server read the *body* as markup, with
links and image references among its tags, and says nothing of markup in
the *summary*, which kyubi's title goes to
([specification, Basic Design and Markup](https://specifications.freedesktop.org/notification/latest-single/),
read 2026-12-22). gpui passes the body on as given. So on Linux another
person's message or display name could put a link with a label of their
choice into a system notification. The core now writes the body so that
it reads as the text it was: `&`, `<` and `>` become `&amp;`, `&lt;` and
`&gt;`, and nothing else changes. Windows and macOS take plain text and
get the body as it is, as does the automation snapshot.

The specification has a server that reads markup say so with the
`body-markup` capability, and a client escape only for such a server
([KDE bug 389323](https://bugs.kde.org/show_bug.cgi?id=389323), read
2026-12-22). gpui 0.3 does not tell kyubi the server's capabilities, so
kyubi always escapes on Linux, and a server without the capability shows
the entities as they are written.

Reason: "The OS is never handed a URL to fetch"
([privacy-and-security.md](privacy-and-security.md)). An entity shown as
written is ugly; a forged link is harmful.

### D322. "Require Tor" turned on ends every connection it refuses in the same turn (proposed)

Chosen on 2026-12-22 for bug B266 ([bug-ledger.md](bug-ledger.md)). When
`network.require_tor` comes to resolve to `true` while kyubi runs:

- **Every running account it refuses is told to stop in one turn**, with
  no drawn delay between them. This is an exception to D11: an observer
  of the network sees the connections close together, which suggests one
  owner. Waiting would keep some of them talking over the user's own
  address after the user asked for that to end, which is worse, and
  quitting kyubi closes them together too.
- **A stop does not wait for the server.** The account's actor drops the
  request it is carrying out. What the send queue keeps stays in the
  store for the next run.
- **A login under way ends where it stands** and is refused. The server
  may already have made the new device, which kyubi then never uses.
- **A setting that cannot be read stops no running account**, and
  refuses a login. The last answer stands for a connection the user has
  already allowed. A new one can be asked for again once the file is
  repaired. At kyubi's start such a file counts as holding `true`
  (D147).

The setting is read again whenever the settings store changes, whatever
wrote it, and in every active profile, shown or not: each profile's own
value decides for its accounts, and the application's for all of them,
which then stop together. That is an exception to the rule between
profiles too (D134), for the same reason. Turning it off takes effect
when the profile is next activated (D240), at the latest at the next
start.

Reason: the setting is a promise about the user's address, so the moment
it is on is the moment it has to be kept.

### D340. A room or an account can be muted for a while, on this machine only (proposed)

An agent proposed it on 2026-12-22, when the owner asked for new ideas
to be built that can be changed or taken out later. A mute that ends by
itself is among the most wanted features of Element
([element-meta 1223](https://github.com/element-hq/element-meta/issues/1223),
71 thumbs up on 2026-12-22).

- **What a mute does.** While it holds, nothing of the room, or of any
  room of the account, posts a desktop notification, a mention included
  ([Q640](open-questions.md#for-the-user)), and its highlights are left
  out of the total in the window title, as D66 leaves a muted account's
  out. The room's own unread marks stay.
- **How long.** For a number of minutes, until the next morning at 08:00
  by this machine's clock (not where its time zone cannot be found out),
  or until it is taken off. It ends by the wall clock, so it survives a
  restart and a sleep.
- **On this machine only.** The push rules on the homeserver are not
  touched. The homeserver never learns of the mute, the user's other
  clients go on notifying, and a mute can't outlive its end because
  kyubi was closed when it came.
- **Where it is kept.** One sealed value in the account's own store
  under its store key (`Purpose::Mutes`), as the thread memory is. It
  names rooms, so it is in no configuration file (D146), and it goes
  with the account. It is a state that ends, not a setting, so the
  settings editor does not list it.
- **Read before anything is reported.** The account opens the value when
  it starts, before it reports an event. A value that cannot be opened
  counts as no mute, and the next mute replaces it: a lost mute costs a
  notification, while a mute nobody can see would silence the account
  for good.
- **One account's mute.** A mute belongs to the account it was set
  through. A room two accounts are in notifies through the other one.
- **`notifications.muted` stays** as the account's lasting mute (D66).
  An account is muted while either holds.
  *Superseded on 2026-12-23 by D504:* the lasting mute is the account's
  level.

Reason: writing `m.push_rules` would tell the homeserver, and a mute
with an end has no form there (the specification's push rules have no
time), so a client has to take it off again and can only do that while
it runs.

### D341. Quiet hours are settings; the system's own do not disturb needs nothing from kyubi (proposed)

Proposed with [D340](#decision-records), on the same day.

- **Quiet hours.** `notifications.quiet_hours` turns them on.
  `notifications.quiet_from` and `.quiet_to` are times of day, and a
  span whose end is not after its start runs over midnight. A span
  belongs to the day it begins on, and `notifications.quiet_days` says
  on which days one begins. On a day of `notifications.quiet_whole_days`
  it is quiet from midnight to midnight. So quiet from 17:00 to 09:00 on
  workdays and all weekend is a span on every day, with Saturday and
  Sunday quiet as whole days. A span only on Monday to Friday would
  leave Monday before 09:00 not quiet, because that morning belongs to
  the span that begins on Sunday. Equal times give no span. The max
  scope is `room` (D145).
- **What they do.** The same as "do not disturb" while they hold: no
  desktop notification. The total in the window title stays, because
  nobody muted anything.
- **The clock** is this machine's local time, read when an event is
  about to notify, so daylight saving time counts at once and a change
  of time zone within five minutes (jiff 1.0.2 keeps the zone it read
  for that long). The time zone is read and never sent. Where the
  machine's time zone cannot be found out, quiet hours do not hold,
  since they would hold at the wrong hours.
- **What cannot be read.** Quiet hours are read together with the other
  notification settings, and one of them that cannot be read reports
  nothing, as NT-12 has it for the others.
- **The system's do not disturb.** Kyubi hands every notification to the
  operating system (D62), as an ordinary one, without sound on Windows,
  and never marks one as urgent or as an alarm (`gpui_platform_windows`,
  `_linux` and `_macos` 0.3.0, `system_notifications.rs`, read
  2026-12-22). Focus on macOS, do not disturb on Windows and the Linux
  desktops hold such notifications back themselves. The wish behind
  [element-web 32383](https://github.com/element-hq/element-web/issues/32383)
  is therefore met by not going around the system, and kyubi does not
  ask the system for its state.

Reason: hours by day and time are a preference, which belongs in the
settings with its scopes, unlike a mute that ends once.

### D342. "Does this notify?" says why a message did or did not (proposed)

Proposed with [D340](#decision-records), on the same day.

- **One question, two subjects.** `notifications::Why` on a message says
  whether it notified, and why not. On a room it says whether a new
  message there would notify now. The answer is a sentence in a small
  dialog, with a button that leads to what decided where kyubi can
  change it: take the mute off, or open the setting.
- **What was decided counts, not what would be.** Each window remembers
  the core's answer for every event its accounts' push rules flagged.
  For a message with such an answer the reason given is that one, even
  if a setting changed since. An event can be decided twice. Once it was
  shown, that is the answer that stays, and otherwise the first one is.
- **For the rest** the account's actor looks for the push rule that
  matches the message now, in what it has stored. No request is made. A
  rule that says nothing is the reason. A rule that would notify now
  explains nothing by itself, so the answer says that kyubi did not
  decide about the message as a new one, and why that happens: it came
  before the window opened or with the first sync, or its settings could
  not be read when it came.
- **"Do not disturb" is named as itself.** The session's "do not
  disturb" turns `notifications.enabled` off for the window (NT-17). The
  reason given is "do not disturb" whenever it was on, and the setting
  only when it was not, because the two are changed in different places.
- **The reasons are the core's.** The core also says what a push rule
  and a room's push mode mean, from plain facts about them. It returns
  which reason applies, and the answer for a room agrees with the
  decision for a message in it. The window only puts it into words.

Reason: seven rules of the core and any number of push rules can silence
a message, and until now none of them said so.

### D330. The core gives a timeline its thread place, and a link moves to the group that touches the removed one (proposed; its first and third points superseded by D615 on 2026-12-25)

The one-time audit of the core's specifications found three live faults
in how threads open
([L1-14, L1-15 and L1-16](audits/2026-12-16-core-specs/L1.md)) and one
sentence of the design that its own reason contradicts (L1-13).

- **The first thread splits, always.** A thread opened from a timeline
  in the centre without a thread place gets a new group to the right of
  the timeline's own, whatever other groups the centre has. Until now
  the core used the default target, so the thread covered another
  conversation wherever the centre had a second group (LT-30).
- **The same edit makes the thread place.** The link is part of `open`,
  so one undo takes back both, a thread that is open already or a
  refused open changes no link, and a timeline in a dock gets none. The
  shell guessed the group from the focus and linked it in an edit of its
  own, which decided over plain data outside the core (D15).
- **Where the split does not fit, a tab.** The thread then becomes a tab
  of the timeline's own group, in place of the timeline's earlier thread
  tab there, and no link is made. The design does not say; this is its
  rule for a navigation panel moved to the centre. Put to the owner in
  [open-questions.md](open-questions.md#for-the-user) ("Where does a
  thread go when its split does not fit?").
- **Tab mode is one edit for both values of `threads.tab_replaces`**
  (D60). `open_thread_tab` takes the setting: off, the earlier thread
  tab stays. A thread that is open is focused, and a docked timeline's
  thread stays out of the dock (LT-16, Q139), with either value. The
  shell's `insert` did neither.
- **Link repair takes the group that touches the removed one.** When a
  group is removed and a split takes its space, "nearest the removed
  one" is the rule: the group in the corner of that split that touches
  it. The bracket beside it, "its last in reading order", named another
  group in some layouts, which need not touch the removed one at all.
  The code always did the first; the design's text is corrected.

Reason: `t` must never hide a conversation the user has on screen, and
what one key does should be one step to undo.

Not chosen: refusing `t` where no split fits, which gives the user no
thread for a reason they cannot see; and keeping the thread place in the
shell with better checks, which leaves the decision unproved.

### D331. After a merge the tab that was in front in the group that goes is in front (proposed)

`merge(group, into)`, `ctrl-w m`, moves a group's tabs into the region's
previous group and focuses it. The design did not say which tab is then
in front, and the core kept `into`'s own. Taken from the recommendation
of [Q632](open-questions.md#for-the-user), and the owner can undo it.

- **The tab that was active in `group` is active in `into`**, as after a
  drop of a whole group on another (`join_group`, D102). One rule serves
  both.
- **A start panel in `into`** gives its place up to the tabs that
  arrive, and the same tab is in front. **A start panel in `group`** is
  closed, so nothing arrives, and `into`'s own front tab stays.

Reason: `ctrl-w m` is pressed in the group that goes. With `into`'s tab
in front the user then faces a conversation they were not looking at,
and kyubi sends its read receipts, since it has focus (B275).

Not chosen: keeping `into`'s tab in front, which leaves what stands
there undisturbed, but is not what the user was reading.

### D332. The requests one gesture causes take turns from one queue, whatever frames they come in (proposed)

[D11](#decision-records) wants jitter between the accounts one user
action makes act. A drag of a window or a divider is one action and
spans many frames, and each frame knows only its own requests, so two
accounts whose panels reached the start of their rows in different
frames asked at once (bug B55).

- **One queue for a workspace**, held and decided in the core
  (`kyubi_core::timing::TurnQueue`,
  [verification.md §11](verification.md#11-timing-schedule), TM-11 to
  TM-25). It remembers each account's latest turn and last send.
- **The rule.** An account that has a turn to come goes with it.
  Otherwise its turn is the later of now and a random gap after the
  latest turn or send of any other account, so it goes at once when the
  others have been quiet that long. Two accounts' turns are then never
  closer than the least gap, and a turn given does not move.
- **When the wait ends**, the queue is asked again whether to send. It
  says to wait on only when another account sent less than the least gap
  ago, as when a stall ends several timers together. The account waits
  that long, and after the wait it asks, by the clock as it then stands,
  for a new turn. So the requests that took a turn keep the least gap
  from every other account's before them, however late the timers are.
- **What takes a turn**: every request for older rows a workspace makes,
  the page after an answer included. So does a request that a selection
  causes once an answer has come, such as going to a pin or a search
  result. The one exception is a request made in the handler of a key
  press or a click itself, in one account: it goes at once, and the
  queue notes it, so that the others keep their distance from it
  ([verification.md §36](verification.md#36-timeline-list), reading 42).
- **What it costs.** An account alone never waits. With others, a
  request waits up to the greatest gap for each account ahead of it and
  once more: with the five seconds of
  [Q378](open-questions.md#for-the-user), the third account of a drag up
  to ten seconds, as in a fan-out of three it was up to fifteen. Two
  accounts that both load page after page take turns, one to five
  seconds between the pages, where each went at its own pace. That
  bounds one asking. A request that is refused when its wait ends waits
  out the rest of the least gap and then as long as a new asking takes,
  and nothing bounds how often: in particular, key presses in one
  account that send requests faster than the least gap can hold another
  account back while they go on.
- **Within one profile**, since a workspace holds one profile's accounts
  (D240). D134 promises no unlinkability there and keeps the gaps of a
  schedule that exists; this is one. So the order of the accounts is not
  random: the one asked about first goes first, which may be the same
  one at every gesture.

`fan_out_schedule` stays for an action whose accounts are known
beforehand.

Built on 2026-12-23 (`kyubi-ui`'s `workspace/page_turns.rs`). The first
screen of a timeline that opens is not among these requests: its actor
loads it at once (bug B472, open).

Reason: the frame is GPUI's unit and says nothing about what the user
did, and only something that remembers the turns can keep a distance
between them.

Not chosen: collecting the requests of a gesture until it ends and then
making one fan-out, which leaves blank rows for as long as the user
drags and needs a rule for when a gesture ends; and a timer for each
account alone, which spreads the requests and rules nothing out.

### D335. A landing run takes twelve features at most (proposed)

It amends [D220](#decision-records), which said six and called that a
guess. On 2026-12-25 more than 40 requests waited, a run that passes
took about an hour whatever it held, and the owner asked whether to
raise the limit. Twelve is Claude's choice.

- **What it gains depends on how often a feature is broken.** 400
  simulated queues of 44 features under D220's rules, with 65 minutes
  for a run that passes and 25 for one that fails (a mean of what the
  runs of 2026-12-23 and 2026-12-25 took, estimated), were done after 9
  hours with six and 4 with twelve if none is broken, 11 and 9 if one in
  fifty is, and 14 with either if one in twenty is. At one in twelve,
  twelve was no slower than six. 16 and 24 gained little over twelve
  where any was broken.
- **What a failure costs.** A culprit in a full batch is alone after at
  most four runs that failed, of 12, 6, 3 and 2 features, and fails
  alone in the fifth. With six it was one run fewer.
- **A long queue is merged in time.** Going through the 42 requests that
  waited on 2026-12-26, to fill a batch of twelve, took five minutes. 28
  of the 40 it tried did not merge, with the run ahead or with the batch
  before them. A script tries them while the run ahead is checked, but
  whenever a request came or went it tried the rest again, and one that
  was still merging when the lock came free lost it to another. Now a
  request that conflicts with the run ahead by itself is not tried again
  on it (85 seconds after such a change), and once the lock is free a
  script merges for a minute and starts with what it has.
- **The free lock is taken in seconds.** With 50 requests it took a
  script some 15 seconds to read them and ask about earlier runs, and
  GitHub often deleted the old lock before its push, which made it start
  over while another took the lock. It now reads all requests with one
  command, and takes a lock deleted meanwhile with the commit it has.

A script takes the number from its own checkout. One that waited before
this landed starts runs of six until its branch has merged master and it
is started again; the request keeps its place.

### D336. A repair that unblocks landings goes first in line (proposed)

It amends the order of [D220](#decision-records), which is the oldest
first. On 2026-12-26 flaky tests, and two proofs near the solver's
limit, stopped run after run whose features had nothing to do with them.
Each repair joined the end of a line of more than 40, behind features
that would fail without it.

A request whose message has, among its trailers, the line
`Unblocks-Landings:` and what it repairs goes before all the others that
wait, after the request of the script that starts the run. It is for a
repair of a test, a check or a proof on master that fails runs which did
not break it, and for nothing else: no feature, and no repair of a
feature that still waits. The line lands with the message, so master
shows who went ahead and why. A marked request is halved and left alone
like any other when its run fails, so a bad one doesn't hold the line.

Rejected: an earlier date on the request, which goes ahead too, but
would stand on master as a false one.

### D337. The tests' mock server is patched so that its drop cannot hang (accepted)

2026-12-26. `wiremock` 0.6.5, the mock HTTP server under matrix-sdk's
`MatrixMockServer`, waits for its own locks with
`futures::executor::block_on` when a server or a guard is dropped.
Inside a poll that has used up tokio's budget those locks never give
way, and the test spins for good. It stopped at least nine tests between
2026-12-22 and 2026-12-26, one of them in a shared landing, each in one
to thirteen of a hundred runs.

- **The patch.** `[patch.crates-io]` puts `crates/wiremock`, a copy of
  0.6.5 with both waits changed, in its place: they run under
  `tokio::task::unconstrained`, so a lock that is free is given. The
  program that ships has no wiremock in it, patched or not.
- **Why not in the tests.** About 70 files start a mock server, and
  matrix-sdk's own helpers (`sync_room`, `ok_and_run`) drop a guard
  inside themselves, in the middle of a test, where no wrapper of ours
  is. Each test was mended by hand until now, and each new one could
  hang again.
- **Leaving it.** Once a release of wiremock drops without a wait that
  tokio's budget can stop, the copy and the entry go. `wiremock-drop` in
  [upstream.toml](upstream.toml) watches for a release. The change has
  not been offered upstream yet, which is the owner's to send.

### D350. A room, an account or a profile can be read-only (proposed)

Built on 2026-12-22 as one of the ideas of that day's list; the owner
has not chosen it one by one, so it stands apart and is easy to take
out: one setting, one core module (`kyubi-core::wrong_account`) and one
gate in the account's actor.

- **The setting.** `composer.read_only`, off by default, settable on a
  profile, a space, an account and a room, the narrower one deciding. So
  an account can be read-only but for one room, and one room can be
  read-only for one account while another account writes there. On is
  the safe value. A `[thread]` block holds for what is sent, voted and
  marked read in a thread; a reaction and a pin follow the room, as the
  send-as check does.
- **What it means.** The account can read there, and nobody else in the
  room sees anything it does. Refused are messages, replies, reactions,
  attachments, polls and votes, pins, invitations, changes to a space's
  list of rooms, and making a room or a direct chat. A typing notice is
  not sent, and a read receipt goes out private at most, whatever
  `privacy.receipts.send` says (none where that is `none`, D522): only
  the account's own homeserver sees it, and without it unread counts
  would never clear.
- **What stays possible.** Joining and leaving, since they say which
  rooms one reads; reporting, which other members do not see; verifying
  a device or a person, and everything the encryption needs, since a
  reader who cannot verify is less safe; and naming the account's
  devices, which is no act in a room, though others can look the names
  up. Each of these has its own question or its own button and does not
  happen by a slip of the hand.
- **One gate.** The account's actor puts every command from the window
  to one function before it carries the command out. The function's
  match names every command, so a new one does not compile until
  somebody says what it is. The core answers (WA-1 to WA-4). The gate
  stands before the send-as check and changes nothing in it.
- **Two rooms and links.** Adding a room to a space writes in both, so
  either being read-only refuses it. A space counts as read-only when
  its value as a space or as a room says so. A link to a room may join,
  and a link to a person may start a chat: which one it is, is asked
  once the link is resolved. A chat started from the member list counts
  as a new one, since the window asks to open an existing chat first.
- **Unread fails closed.** When the setting cannot be read, what others
  would see is refused, as `composer.confirm_send` does.
- **What was sent before is sent.** A message queued while the account
  was offline still goes out when it is back, though the room has become
  read-only since: the user sent it when it was allowed.
- **The composer says so.** In a read-only room the composer's place
  holds a line that says that the room is read-only for this account.

Reason: with several accounts in one window, the costly mistake is to
act as the wrong one, and an account kept only to watch has no use for a
composer. Rejected: refusing private receipts and joining too, which
would leave a room unread for ever, and make the user turn the setting
off to do what a reading account does.

### D351. Text copied as one account asks before it is pasted as another (proposed)

Built on 2026-12-22 from the same list as
[D350](#d350-a-room-an-account-or-a-profile-can-be-read-only-proposed),
and as easy to take out.

- **What it does.** Kyubi remembers which account a copy was made as.
  When that text is pasted into a timeline or thread panel of an account
  the setting covers, whether in the composer, a caption or another of
  the panel's fields, kyubi asks first and names both accounts. Yes
  pastes it, and the same copy is then not asked about for that account
  again.
- **The setting.** `composer.paste_check`: `other-account`,
  `other-profile` or `never`, from the safest to the least safe, down to
  a room. The default is `other-profile`: a profile is the boundary
  between accounts that must not be linked, and copying between the
  accounts of one profile is ordinary use. A value that cannot be read
  counts as `other-account`.
- **What is remembered** is the account, its profile and a keyed hash of
  the text, in memory only, until the next copy. The text itself is not
  kept, nothing goes on the system's clipboard beside the text, and the
  key is made at random for each run.
- **What it does not see.** A copy made in another program, text typed
  by hand, a part of the copied text, a copy that another program
  changed, and a paste outside the timeline and thread panels, such as
  in a new room's name. It is a guard against a slip, not a wall.
- **The core decides** when to ask (WA-5 to WA-8).

Reason: a pasted message is the easiest way to link two accounts by
hand, and nothing else in kyubi watches the clipboard. Qubes OS makes
copying between its compartments a step of its own for the same reason
([documentation](https://doc.qubes-os.org/en/r4.3/user/how-to-guides/how-to-copy-and-paste-text.html),
as the list of ideas cites it). Rejected: writing the account beside the
text on the clipboard, where every other program could read it.

### D360. Message search reads the messages the account already keeps, and makes no index (accepted; the choices listed as proposed are proposed; [D890](#decision-records) replaces "Nothing new is stored", "What can be found" and "One account at a time")

The design asked for a message search over matrix-sdk's search index,
which was to be new data at rest and so needed its encryption settled
first (D14). Checked on 2026-12-22 against matrix-sdk 0.20.1 and
matrix-sdk-search 0.20.1:

- the index on disk keeps each room in a directory named by its room ID
  (`RoomIndexBuilder`), encrypted or not, which kyubi's rule on
  identifiers in file names forbids and which tells a thief with the
  disk every room of the account;
- the index in memory is lost at each start, and the only way to fill it
  again, `EventCache::run_search_backfill`, goes on to page through
  three months of every joined room on the homeserver;
- its tokenizer splits at spaces and punctuation, so a run of Japanese
  or Chinese text is one word and nothing inside it is found;
- kyubi builds matrix-sdk with that search on (`experimental-search`),
  so every account has been indexing every message in memory for nobody.

So:

- **Nothing new is stored.** A search reads the messages of the
  account's own event cache, which is already encrypted under the
  account's store key (D14), decrypts them in memory, and looks through
  them. What it read is dropped when the search closes.
- **The feature goes**, and with it tantivy and some forty crates.
- **What can be found** is what this computer holds: the messages synced
  or scrolled to. The search says how many messages it looked through
  and how far back they go, and counts those the account could not
  decrypt. In one room it loads older messages when asked, which is the
  request scrolling back makes (egress row 1), ten times at most for one
  asking.
- **Nothing is asked of the server otherwise.** The homeserver's own
  `/search` would learn the query and finds nothing in encrypted rooms,
  so kyubi does not use it. A result shows its sender's avatar only
  where the image is here already, and the initials otherwise: fetching
  it would tell the server whose messages the words typed found.
- **One account at a time** (D11). A search is of one room, or of every
  joined room of one account.

The cost is time: every search of all rooms decrypts every stored
message again. Rooms are read one after another, the most recently
active first, and what is found shows as it is found (**proposed**). An
index of kyubi's own, in a file named by a random UUID, stays possible
if this proves too slow with a large account.

### D361. What a message search finds, and how it is used (accepted; the choices listed as proposed are proposed)

- **Words.** The query is split into words at white space, and a message
  is found when every word finds it. Case is folded. A word is looked
  for anywhere in the text, inside other words too, so Japanese works
  and a part of a link finds the link.
- **Filters** (**proposed**, after Discord and Slack). A word starting
  with `from:` finds messages by a sender whose display name, a word of
  it or user ID begins with the rest. `has:` finds those with an
  `image`, `video`, `audio`, `file`, `link`, `poll` or `sticker`. The
  beginning of either is enough, since the search runs while the user
  types.
- **What is searched.** The text of messages, captions and file names,
  stickers' descriptions, and polls' questions and answers. An edited
  message is searched as its latest edit has it, and only that. A
  deleted message is not found, and goes from an open search of its room
  within about a second. A search of every room is as its messages were
  when its words were typed (**proposed**), since looking again means
  reading every room.
- **Order.** The newest first, at most 200 shown (**proposed**), with
  the number found.
- **The search is a panel**, a navigation panel like the member list,
  opened from a room for that room and from anywhere for the account's
  rooms. `/` in a timeline and `secondary-f` search the room,
  `secondary-shift-f` all rooms, as in editors, and a button in the
  timeline's header and the room's menu do it by mouse. The results
  update as the user types.
- **Opening a result** selects the message in its room's timeline when
  that has loaded it, and otherwise opens it with its context in an
  event panel (D68), as a pinned event opens.
- **The core decides** which messages a query finds, which of a
  message's edits stands, which results are kept, what is highlighted
  and which part of a long message is shown
  (`kyubi-core::message_search`, verification.md section 103).
- **The query is content.** It is in no log line and leaves the machine
  in no request.

### D362. The room info panel (accepted; the choices listed as proposed are proposed)

A panel of (account, room) says what the room is: its avatar, name and
whole topic, its address and room ID with a button to copy each, how
many people are in it, whether it is encrypted, who can join, who can
read its history, the account's own role, and the room's version
(**proposed**). Beside them stand the ways on: search, members and
settings. Pinned messages and threads belong to a room's timeline and
are opened there. The panel opens from the timeline's header, the room's
menu, the palette and `space o i`, and `i` in the navigator is left to
its own meaning.

The panel reads the account's store alone, follows the room's state
while it is open, and sends nothing, but the fetch of the room's avatar
where no view showed it before (egress row 3). The room ID and address
are drawn and copied and are in no label, accessibility ID or snapshot
(D92). Changing the name, topic or avatar is not part of it yet
([TODO.md](../TODO.md)).

### D370. The quick switcher: `secondary-k` goes to any room, space, panel or view by name (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for the parts of the design that are not
built, the quick switcher among them (D119 gave it `secondary-k`, D112
its place as an overlay). The choices below are the building agent's,
made so that they can be changed after the owner has used it.

- **What it lists** (**proposed**). Every room and top-level space of
  every account the window shows, a room of two accounts once under each
  (D38), then the open panels that are not a room's timeline (a thread,
  a member list, a settings editor), then the views no panel shows. The
  rooms and the views are the new-tab panel's (D112), from one source
  and in one order: it takes the whole order and leaves out the spaces
  and the open panels, which can be gone to and not opened in a tab's
  place. A room or a space an account is invited to is listed as a room,
  marked "Invited" and ordered with what is unread; going there shows
  the invitation (D280).
- **Its order is the core's** (**proposed**; component 104 in
  [verification.md](verification.md)). With nothing typed: the five
  places focused last in this window besides the one the focus is in,
  the latest first, so that `secondary-k` `enter` goes back and forth
  between two rooms; then rooms with a mention; then rooms with
  something unread; then the rest as given; and last the room the focus
  is in, which from the navigator is the room in view. The places
  focused last are read from the layout's jump list, which is kept for
  the session only, so nothing new is stored. After a jump back that
  list still ends with the room jumped back from, so the order is the
  list's and not always the order of leaving; a room opened then drops
  the ones ahead of it. With something typed, the places whose *name*
  has the query stand before those found by other words (the account's
  label and the room's alias), each part by the core's `rank` score
  (KT-11), and equal scores in the order above. (Superseded by D551:
  names and other words stand in one order, by how well they fit.)
- **`#` and `@` narrow it** (**proposed**). A query that starts with `#`
  lists only rooms that are not direct messages, and one that starts
  with `@` only direct messages, as Discord has it; what follows is the
  query. A room's whole alias, without its `#`, is among its words, so
  an alias typed as it is written finds its room.
- **`enter` goes there, as a click in the navigator does** (D99, D200).
  An open room is focused where it is. Any other opens as the
  navigator's preview, in the most recently focused group of the centre,
  so that going from room to room by name leaves no row of tabs behind;
  the keyboard is then in the room's composer. This replaces the older
  proposal by which each open made a tab. `shift-enter` opens a tab that
  is kept, as it does in the navigator, `secondary-enter` a new group to
  the right, as in VS Code's quick open, and `secondary-shift-enter` one
  below. A click takes the same modifiers. A space is shown in the
  navigator, which takes the focus; a panel is focused; a view opens.
- **It opens from the navigator, not from the focused panel.** The core
  has no kind of open for "the focused group if it is in the centre"
  ([Q333](open-questions.md#for-the-user) (b)), and needs none: opened
  as the navigator's, a room lands where a room clicked there would, the
  navigator's target link included.
- **In every preset,** in text too: `secondary-k`, and `space space` in
  the vim-like one. Pressed again it closes. From the command palette it
  changes to the switcher, and `palette::Open` changes back.
  `navigator::FindRoom` loses its chord and stays in the palette. For
  the mouse the field in the window bar has two halves: "Go to a room"
  opens the switcher and "Run a command" the palette.
- **The list is a picture of the moment it opened** (**proposed**). A
  room, a space or an account that is gone by the time it is chosen is
  refused, and no account is asked for it. The new-tab panel ranks anew
  with each frame, so a mention that arrives moves its rows.
- **Closing it gives the keys back** to the composer or field it was
  opened from, as closing the palette does (B310). `enter` held down
  goes there once and does nothing in the room it reaches.
- **One account acts.** Listing and typing read what the accounts
  already hold and ask no server anything; opening a room asks that
  room's account alone (D11). Entries name rooms by position and by
  name, never by a Matrix identifier.

Reason: finding a room by name is the fastest way to it for both of
D200's readers, whichever account it is on. The navigator's filter only
finds rooms of one tab of one account.

### D380. An unpin removes every entry of the event (accepted)

Chosen on 2026-12-22 under the owner's go-ahead of that day, by which a
choice that can be reversed is made without asking and undone later if
the owner dislikes it. It answers
[Q316](open-questions.md#for-the-user).

- **The rule.** An unpin sends the room's `m.room.pinned_events` list
  without any entry of the event, however often the list holds it. The
  entries of other events keep their order and their repeats. An unpin
  of an event the list does not hold still sends nothing, and a pin is
  unchanged: it adds the event at the end, once.
- **Unlike the SDK.** matrix-sdk 0.20.0's `Room::unpin_event` removes
  the first entry alone (the locked 0.20.1 does the same). For a list
  that holds the event once, as a client that checks before it pins
  leaves it, the two send the same list.
- **Where it lives.** `kyubi-core::pins`, PN-3
  ([verification.md §40](verification.md#40-pinned-events)).

Reason: a list can hold an event twice through another client's doing,
and the specification's schema says nothing against it. Removing one
entry then leaves the event pinned after kyubi has said "Unpinned", and
the user has to unpin it again to get what they asked for. Nothing is
lost by removing the repeats, since a second entry of one event says
nothing the first does not.

It can be reversed: PN-3 goes back to the first entry, whose
specification and proof are in the history, and no stored data or
setting depends on the choice.

### D381. The readings of Q285, Q286 and Q320 hold (accepted)

Three questions held calls of the core that were proved and not wired:
the parent of a room added to a space
([Q285](open-questions.md#for-the-user)), a poll's back-fill when sync
returns ([Q286](open-questions.md#for-the-user)) and the move to an
unread thread that waits for the thread list
([Q320](open-questions.md#for-the-user)). On 2026-12-22, under the
owner's go-ahead of that day for choices that can be reversed, the
specifier's readings are kept as the questions list them, and the shell
calls the core on them. One detail of the first differs from how
verification.md §14 had the shell ask:

- **An add asks twice.** The window asks `space_add_permit` for the
  account shown, with what the accounts reported when the dialog opened
  and when the room was picked. The account's actor, before it sends
  anything, asks again with its own reports as they are then. A level
  that dropped in between sends neither event, and the user is told
  which of the two the account may no longer send. A removal asks
  `space_edit_permit` again in the same way.
- **A pick is asked about once.** What an account's actor says of a room
  counts for the pick that asked; an answer that comes after the user
  went on is dropped.
- **A room added again** to a space that lists it keeps the order and
  the suggestion the space gives it. The core does not decide this: the
  shell copies two fields of the event it replaces.

Reason: each reading is the careful one of its question (nothing is sent
that was not asked for, one wait for each return, at most one move for a
press), and the proofs stood unused. Any of them can be changed later by
a change of the specification, and none is stored.

### D382. Links, spoilers and details act wherever a message is drawn (accepted)

Replaces two proposed points: D136's that thread panels and the event
panel draw rich text read only, and D139's that they draw every
`details` open. Chosen on 2026-12-22 under the owner's go-ahead of that
day.

- **The same in three panels.** In a timeline panel, a thread panel and
  an event panel a click on a link, a masked spoiler or a summary, and
  `o`, `g h` and `g d` on the selected message, do the same. The actions
  keep their names, `timeline::OpenLink`, `timeline::ToggleSpoilers` and
  `timeline::ToggleDetails`.
- **Each panel for itself.** What is revealed or open, and the link's
  question, belong to the panel. The question is decided by the network
  policy of the panel's own account, and the core is asked again when
  the user confirms.
- **`details` start closed** in all three.
- **Forgotten with the rows.** When a thread or an event is loaded
  again, its rows may be numbered anew, so what the panel had revealed
  is masked.
- The pinned list and reply previews stay one line of plain text.

Reason: a message that reads one way in the room and another in its
thread is a surprise, and a spoiler in a thread could not be read at
all.

### D390. An identity reset deletes nothing until the server has taken the new keys (accepted; the choices listed as proposed are proposed)

Kyubi had no way out for a user with no other verified device and no
recovery key: such an account cannot send encrypted messages.
[accounts-and-crypto.md](accounts-and-crypto.md#resetting-the-identity)
named matrix-sdk's `Recovery::reset_identity()` for it, which was never
built.

- **Kyubi's own order.** The SDK's call deletes the key backup and
  switches secret storage off, and only then asks the server to take the
  new keys. Kyubi asks first, and deletes the old backup only once the
  server holds the new identity. Cancelling, a wrong password or a lost
  connection therefore costs nothing.
- **The core decides the run.** `kyubi_core::identity_reset`
  ([verification.md §106](verification.md#106-identity-reset)) holds the
  stage and answers each input with the one call to make next. The
  account's actor makes the call and hands back how it ended. The core
  also says from the crypto store whether the server took the keys: a
  new master key whose private keys this device holds, whatever the call
  said.
- **Once taken, it is finished.** After the server took the new keys the
  run cannot be cancelled, and a step that fails is tried again from
  where it stopped, never from the start. If a backup is in the way of
  the new one, it stops at the deletion and tries again from there.
- **Not stored.** Where a reset stood is forgotten when the program
  ends. Another reset repairs what the first one left.
- **Nothing beside it.** While a reset runs, the account refuses to set
  up recovery, to take or replace the recovery key and to verify this
  device with another.
- **Sync rests while keys are offered.** The account stops syncing while
  the server is asked to take the new keys, and goes on after. That is
  up to two minutes for an approval, and longer while a failing server
  makes the SDK repeat the request. matrix-sdk 0.20.1 otherwise may read
  an older answer about the user's keys as a newer one and throw the new
  private keys away ([B333](bug-ledger.md#entries)).
- **Safer ways first** (**proposed**). The dialog names another device
  and the recovery key unless the account is known to have neither, and
  the reset's button is shown only while the device is unverified or
  recovery is incomplete. The palette offers it for any account.
- **A new recovery key comes with it** (**proposed**). The reset turns
  the key backup on, also where another client had switched it off: an
  account that has just lost its history is the one that needs it.
- **A lost recovery key alone needs no reset.** Where recovery is
  enabled, so that this device holds every secret, it makes a new one
  with `Recovery::reset_key()`.

Reason: a reset is asked for by someone who has already lost something.
The SDK documents that a failure midway leaves the account inconsistent
and expects the user to run it again; the order above makes the costly
half impossible to reach by accident.

### D391. A row's missing key is fetched from the backup as KS-42 says, before Q308 is answered (accepted; the readings of Q308 are proposed)

`encryption.backup_download = once-and-per-message` was registered with
[D46](#decision-records) and changed nothing: its fetch waited for the
owner's answer to [Q308](open-questions.md#for-the-user).

- **It is built as specified.** At the first sight of a row that the
  account's own client could not decrypt for want of a key, the
  account's asker has `SessionFetch::row_seen` say whether the key of
  the row's session is fetched, and makes that one request to the
  account's own backup
  ([verification.md §3](verification.md#3-key-pool-policy), KS-42). A
  page of rows of one session makes one request.
- **Few at a time.** One account makes at most four of these requests at
  once and gives each 60 seconds, so neither a page of rows of many
  sessions nor a member who makes sessions up sends a burst. A session
  ID that is not a public key in base64 names no Megolm session and is
  not asked for: its sender wrote it, and it goes into the request's
  path.
- **A pooled attempt asks nothing** (D46): the candidate's side has no
  way to the fetches.
- **Known limits.** A row seen before the recovery key was entered has
  spent its fetch, so if the whole download then fails, that row waits
  for the next run ([Q308](open-questions.md#for-the-user), reading 4).
  A key that arrives while the identity is reset may be marked as backed
  up in the old backup and so be missing from the new one (matrix-sdk
  0.20.1 takes its backup lock for the whole download and not for a
  single key); read from source, not seen.
- **Q308 stays open.** Its readings are what runs until the owner
  confirms or changes them; each lives in the core's two functions.
- **matrix-sdk's own strategy is not used.** `AfterDecryptionFailure`
  would also fetch for a pooled attempt, which D46 rules out.
- **Off by default.** `once` stays the default. The fetch tells the
  homeserver when the account shows a message, which D46 accepts only
  where the user turns it on.

Reason: the owner asked on 2026-12-22 for what the design holds and the
code lacks, and prefers to correct a working choice over waiting for it.
The setting said that it did something, and did not.

### D392. Without a keyring, one passphrase opens the installation's keys (accepted; details of D14)

[D14](#decision-records) decided on a passphrase where no keyring
exists, and kyubi stopped with an error there. Now it asks for one.

- **The file.** `<data>/keys.enc` (`KYK1`,
  [the plan, 2.2](plans/on-device-data-security.md#22-master-envelope-format-datakeysenc-kyk1))
  holds the state key and every account's store key, sealed with
  XChaCha20-Poly1305 under a key Argon2id derives from the passphrase:
  64 MiB, 3 passes, 4 lanes, the second choice of
  [RFC 9106, section 4](https://www.rfc-editor.org/rfc/rfc9106#section-4).
  The header with these numbers is authenticated. The keys are sealed as
  plain bytes, not as the plan's JSON, and the file is readable by its
  owner only. Sessions stay in `session.enc` under the account's store
  key, so a refreshed token never touches `keys.enc`.
- **Read numbers are bounded.** The core refuses numbers below 16 MiB or
  above 1 GiB, more than 16 passes or lanes, or none, before any memory
  is taken, so a planted file cannot exhaust it.
- **Once there is a `keys.enc`, it is used**, also when a keyring opens
  later. Otherwise a keyring installed afterwards, which holds no state
  key, would have the accounts moved aside.
- **Accounts sealed under the keyring are never given up for a
  passphrase.** When the keyring does not open, there is no `keys.enc`
  and the root holds a registry, kyubi stops, says so and changes
  nothing: a new passphrase could not open those accounts. This is the
  safe answer to [Q336 (g)](open-questions.md#for-the-user), which the
  owner may still change.
- **Two kyubis on the same data lose none of each other's keys.** No
  single-instance lock exists yet (`TODO.md`), and a keyring has an
  entry for each key where `keys.enc` is one file. So a write holds the
  lock of `<data>/keys.lock` and starts from what the file holds then,
  and a new file is made only after the question above was asked once
  more under that lock.
- **A new passphrase has at least 8 characters** and is typed twice. Any
  character counts. A lost one cannot be recovered; the window says so.
- **Not in this record:** choosing the passphrase where a keyring works
  (`privacy.at_rest.key_storage`), moving between the two, changing the
  passphrase, key files and locking; all in the plan.

Reason: kyubi did not start on a system without a Secret Service, such
as a minimal desktop, which D14 meant to serve. This does not settle
Tails: a Secret Service may open there and forget its keys when the
system shuts down, and kyubi would then use it
([Q690](open-questions.md#for-the-user)).

### D393. A recovered device that reads as unverified asks for its own keys again (accepted)

A recovery can leave the device that made it unverified in two ways (bug
B336): an older `/keys/query` answer that the SDK handles last puts the
device's unsigned copy back, and nothing asks again until the user's
keys change; or the device's signature never got to the server, because
its upload failed or came before the device's own keys were there. An
account whose own device reads as unverified while the account holds its
private self-signing key therefore asks the homeserver for its own
user's keys once more after 5 seconds, and signs the device if the
answer has it unsigned too; it does so once more after another 30 if
that changed nothing; then it leaves it until the device has read as
verified in between, or the account has come back online: it reaches its
homeserver again after it had not, the first time in a run and the first
time after a reset included. The core decides whether and when; the
shell waits and asks.

It asks whatever its store says, since the SDK reads anew whether the
device is verified only after an answer, and it asks again right after
it has signed, since a signature that was uploaded is in neither.

Reason: only entering the recovery key, a reset or a verification gives
a device that key, and each of them means to sign it. Signing again adds
no trust the key's holder does not have. Two requests for each start,
each reading as verified and each return of the connection bound what a
truly unsigned device costs. The connection counts because a request
made while the server is out of reach is spent without an answer: an
account that started offline would otherwise use up both and stay
unverified until the next start.

### D394. While a verification runs in a room, short syncs send its replies and read late messages again (accepted)

Matrix-sdk runs two syncs for an account, the room list's and the
encryption's, and an in-room verification falls between them in two
ways. Its replies, made while the room list's sync handles the other
side's message, wait until the encryption's sync next asks, up to 30
seconds (bug B450). And a message that comes before the key that opens
it never reaches the verification, which then stands still for good (bug
B451, [Q247](open-questions.md#waiting-on-upstream)). The SDK makes
neither the sending nor the reading public.

- **The replies.** After each step of a flow in a room, kyubi makes one
  sliding sync request of its own, with the encryption extension and a
  poll time of zero, and the SDK sends what waits around it. All of them
  are one connection, `main-sync`, since the SDK asks for the devices of
  every user it tracks again when a connection begins (bug B452).
- **The messages.** When a room key opens a verification message that is
  already there, kyubi asks for the room's events from that message on
  once more, on the connection `notifications` and without the
  encryption extension. [D395](#decision-records) says when, and how far
  back.
- **What the server sees.** One more short request to the account's own
  homeserver for each step, and one or two for a late key. The names are
  those of matrix-sdk's guide and of matrix-sdk-ui's notification
  client, so none is kyubi's own ([D23](#decision-records)). The shape
  is: no stock client asks for the encryption extension without its
  to-device messages, or for a room without its state, so a server that
  looks for it can tell that this client does more than the SDK's own
  syncs, while a verification runs. D23 promises no more than plain
  names.
- **What it costs.** The SDK's documentation wants the encryption
  extension on one sync at a time. The part that must not be doubled is
  the to-device messages, which these requests do not take. What is left
  is that two syncs may upload the same one-time keys at once; if
  another device claims one between the two, one message to this device
  may not open. The window is one round trip in a flow whose count of
  keys also changed. And a reading that finds a message newer than the
  account has shortens the room's open timeline to the events it asked
  for until it loads the older ones again.
- **A stop ends it.** Stopping sync ends the request that runs and lets
  no other start, so a reset's rest from sync
  ([D390](#decision-records)) is one from these too. What the SDK does
  with an answer it already has goes on, as after its own syncs.
- **When it goes away.** Once matrix-sdk sends the replies of its room
  list's sync itself and hands a message decrypted late to its
  verification
  ([matrix-rust-sdk#7490](https://github.com/matrix-org/matrix-rust-sdk/issues/7490)).

Reason: comparing emoji took from half a minute to a minute longer than
it had to in about two of three attempts, and one in twenty never got
past the other side's "ready". Restarting the account's sync would also
send the replies, but it interrupts every room for about a second at
each step.

### D395. The core says from which message on a room is read again for a late key (accepted)

A user whose verification request is their first message in the room, or
the first after a change of members, sends it with a new room key. When
the key comes second, the account was never shown the request
([Q247](open-questions.md#waiting-on-upstream)). The reading of
[D394](#decision-records) can bring it back, but the SDK handles every
event a reading brings, and it has forgotten the requests that ended: an
old one is new to it, asks the user again, and cancels a flow that runs
with the same user.

- **What is read.** At each room key that comes, the account looks at
  the room's last 20 events, as far as it holds them, and gives them to
  `kyubi_core::key_verification::read_from` (KV-18 to KV-22): which of
  them were there before the key that opens them, which are requests or
  steps, and how it stands to their flows. The room is read from the
  first message worth it that has no harmful request after it, and not
  at all if there is none. So a reading starts at the late message, not
  a fixed number back.
- **What is late.** A message that shows within 1.5 seconds of its key,
  or that is still not decrypted though its key is here. Every later
  message of the same sender is opened by the same key and came in time.
- **For whom.** For flows that run and for new requests alike, in every
  room. A request that names somebody else is not read.
- **How often.** Up to nine looks within ten minutes after a key, the
  first at once and the second after a second; two when no message
  waits. A step is read once with its key; a request until the SDK takes
  it, since it drops one from a device whose keys it does not hold yet.
- **What is remembered.** The requests the account has seen since kyubi
  started, in memory. A flow it has not seen counts as ended when the
  room's messages show its end, or a step by another of the user's
  devices.
- **What it costs.** The SDK marks the room's members as not known
  before a reading, as it does before every room subscription, so the
  account's next message there asks for them again and goes out under a
  new room key. The server can tell that the first event it is asked for
  belongs to a verification.
- **What stays lost.** A request that decrypted in time and came from a
  device the SDK did not know yet, unless its key comes again; and one
  that another event followed in the same sync, of which a room that is
  not open brings only the last.

Reason: a request nobody sees is worse than a slow one, since the asking
side waits for ten minutes and neither side is told why. The rule is in
the core because a reading one message too long cancels what it should
help.

### D396. An account asks for its own user's devices once more after it comes online (accepted)

When a sync connection begins, matrix-sdk asks for the keys of every
user it tracks beside the first request, and that request's answer names
no changes. A device that is added between the two answers is in
neither, and the account does not know of it until its user's devices
change again (bug B457): it never shows a verification request from that
device and sends it no room keys.

- **What is asked.** Five seconds after an account has come online, in
  the sense of [D393](#decision-records), it asks for its own user's
  keys once, whatever its device reads as and whether or not it holds
  the self-signing key. A new return within the wait begins the wait
  anew, and one while a request is out has another follow, since the
  request may have been answered before the gap ended.
- **One rule with D393.** `kyubi_core::identity_reset::own_keys_step`
  decides both, so that no two requests are out at a time and none runs
  beside an identity reset. For a device that reads as unverified and
  could sign itself, the question is the first of D393's two. Only for
  such a device does the account sign after the answer; the core says so
  with the request.
- **What it costs.** One request for each return of the connection,
  which any client may make at any time. The first request of the short
  syncs' connection ([D394](#decision-records)) would have closed the
  gap for every tracked user, but a second connection at each start sets
  kyubi apart from a plain SDK client (D23).
- **What stays.** Another user's device that is added in the same gap is
  known once that user's devices change again. And the wait is a guess:
  the SDK does not say when the encryption's sync had its first answer,
  only when the room list's had, which is asked for at the same time and
  is the larger one. Last, the SDK takes whichever answer it handles
  last for the newest: if a device is added while the question is out,
  and the SDK's own query for it is answered and handled first, the
  older answer takes the device away again, until the next return or
  change. The two must overlap to do so.

Reason: the gap was 0.2 to 0.7 seconds against a server on the same
machine and is longer over Tor, and a user who sets up a second device
has both running. The request that is lost there is the one they are
waiting for.

### D400. High contrast is a setting of its own beside light and dark (accepted)

`appearance.contrast` is `normal` or `high`, for a profile, and
`appearance.mode` goes on choosing light or dark. The two together name
one of the four built-in themes. The palette offers the contrast that is
not in use (`appearance::SetContrast`), and the settings editor both.

- **Not a theme's name.** `appearance.light_theme` and
  `appearance.dark_theme`, which come with theme files, would make a
  person who needs high contrast set two things, by names they would
  have to know. They will name the themes of normal contrast.
- **Room for the system's answer.** If kyubi comes to read the operating
  system's high-contrast setting (Q62), `system` becomes a third value.
  Nothing else changes.
- **More than colours.** Under `high` nothing is drawn fainter than its
  token (`Tokens::faint`), the colours a sender chose are left out, and
  a masked spoiler shows the word "Spoiler" in place of its text. The
  two blocks of near-equal colour that hide a spoiler otherwise cannot
  be told from the page by everyone who needs this theme.
- **Names keep their colours.** The identity colours of both themes,
  grown or not, have 7:1 on every background a message has, so the rule
  that names fall back to plain text does not apply to them. A test
  holds this.

Reason: the design had the two themes and their values since D98 and
nothing drew them. The owner asked on 2026-12-22 for the unbuilt parts
of the design to be built; the shape of the setting is this record's.

### D401. Contrast follows the operating system by default (accepted)

`appearance.contrast` gets `system`, and it is the default. It uses the
high-contrast themes exactly when the operating system reports that the
user wants high contrast: a contrast theme on Windows, "Increase
contrast" on macOS, `contrast` of the desktop's settings portal on
Linux. `normal` and `high` go on deciding alone. A system that cannot
say, such as a desktop without a portal, means normal contrast. The core
decides (AP-3 to AP-6,
[verification.md §12](verification.md#12-appearance-resolution)). This
answers Q62.

- **When a change is noticed.** The Linux portal says so at once. GPUI
  0.3.0 passes neither Windows' nor macOS's notice on, so there kyubi
  asks again whenever one of its windows becomes active or turns light
  or dark. A person who turns contrast on with kyubi in front, by a
  keyboard shortcut, sees it at once if that also changes light to dark
  or back, as Windows' default contrast theme does, and otherwise once
  they come back to the window.
- **Tried in the running app on 2026-12-22.** On Linux with a stand-in
  for the portal: at the start, on each change, and on the way back from
  `normal`. On Windows Server 2025 (on-ci run 51166453035), by turning
  the default contrast theme on and off: at the start, on each change
  without a switch of windows, and `normal` stays normal. Not tried on
  macOS.
- **kyubi's own colours.** A Windows contrast theme has colours of the
  user's choosing, and kyubi draws its own two themes instead of them.
  Taking them over needs theme files first.
- **The palette** offers the contrast that is not in use and "Use the
  system's contrast", so choosing one by hand can be undone.
- **No new code to trust.** `ashpd` 0.13, `windows` and `objc2-app-kit`
  are in the build through GPUI already. The Windows call is in
  `kyubi-platform` (D35). The portal is asked over the session bus, as
  GPUI asks it for light or dark, so nothing leaves the machine.

Reason: a person who needs high contrast has told their system already,
and should not have to find the setting in an interface they cannot read
well.

### D410. Mentions are atomic pieces of the draft, chosen from a menu that opens as you type (accepted; the choices listed as proposed are proposed)

[ui-and-keyboard.md](ui-and-keyboard.md#the-composer) has promised `@`
and `#` completion and real mentions since the first design, and the
core has held the rules of a mention's range since 2026-12-07 (SL-6 to
SL-9). Built on 2026-12-22 as follows.

- **When the menu opens.** `@` completes people, `#` rooms, `:` emoji
  and a `/` at the start of a message slash commands, while the caret
  stands behind the sign in the same word and the sign starts the word:
  it stands at the draft's start or after a space, an opening bracket, a
  quotation mark, one of Markdown's marks but the backtick, or a
  character outside ASCII, so that text without spaces between words
  completes too. An address such as `name@host` opens nothing, `:` waits
  for two letters so that `:)`, `:-D` and `10:30` stay text, and an edit
  has no slash commands (D250).
- **The keys.** The first entry is selected. `up` and `down`, `ctrl-n`
  and `ctrl-p` move and wrap; `enter`, `tab` or a click takes the entry,
  as chat apps and code editors do; `escape` closes the menu until
  another word is begun. `tab` with no menu open opens it for the word
  before the caret as a person's name. A short code typed whole
  (`:tada:`) becomes its emoji at the closing colon while its menu is
  open. `secondary-enter` always sends.
- **What a mention is.** A person, a room, or `@room`, as one inline
  token of the text field, drawn as a pill in the person's or the room's
  colour, deleted and stepped over as a unit. A space is put behind it,
  and behind an emoji or a command, unless a space, a closing bracket or
  mark, or a punctuation mark is there. The core says what an edit of
  kyubi's own does to the tokens (SL-6 to SL-9), and the field says it
  for typing; a test holds the two to one answer.
- **Who is offered.** The room's joined and invited members as the
  panel's account sees them, those who wrote last first, never the
  account itself. The list is read from the store first and then, if the
  store does not hold every member, from the account's own homeserver,
  as the member list is. `@room` is offered only where the account may
  notify the room. Rooms are the ones the account has joined.
- **What is sent.** `body` holds the name with its sign (`@Carol`,
  `#gardening`; a person without a name by their user ID) as text,
  `formatted_body` a `matrix.to` link with the name as its text, and
  `m.mentions` each person once and `room` for `@room`. Every text and
  every attachment says whom it mentions, nobody included
  (**proposed**): without the field, other clients fall back to
  searching the text for their user's name. The account itself is left
  out, as the specification asks. The link is made in the account's
  actor by the verified writer; no user ID reaches the interface for it.
  With `composer.markdown` off a mention still has its link and nothing
  else is formatted.
- **An edit has mentions too.** The mentions of the edited message are
  pieces of its draft again, and the edit's `m.mentions` holds those
  that are left and those added. Who was mentioned without the draft
  showing it, as in a reply by some clients, stays mentioned. This
  replaces D250's line that an edit's mentions stay as they were.
- **`@` on a message** mentions its sender in the composer.
- **A forwarded message calls nobody.** Whom it mentioned is a link or a
  name in the draft that D252 makes of it, never a mention
  (**proposed**): they were called once, in the room it was written in.
- **A message to several rooms calls nobody.** Its mentions go out as
  their names (D132, **proposed**): whom a pill names is a person of one
  account's room, who may not be in the others, and a link would tell
  those rooms of the first. *Superseded by D236 on 2026-12-23.*

Reason: a mention that is a range the user can edit into would name one
person and link another. The text field already keeps atomic tokens with
their undo history, so the draft and what is sent have one source.

### D411. One emoji picker, for the composer and for reactions (accepted; the choices listed as proposed are proposed)

The reaction picker held forty emoji and the composer had none
([emoji-and-icons](research/2026-12-21-emoji-and-icon-sets.md) covers
how they are drawn, not how they are chosen).

- **One picker.** A grid of every emoji of the bundled table by
  category, with a filter over names and short codes, over the panel
  that asked. `composer::PickEmoji`, `secondary-e` and a button in both
  composers put the emoji at the caret; `timeline::PickReaction` (`+`)
  sends it as a reaction, with the questions a reaction asks.
- **Keys and the mouse alike.** The filter has the focus. The four
  arrows move in the grid, `enter` takes the emoji and closes,
  `shift-enter` or a click with `shift` takes it and leaves the picker
  open in the composer, `escape` closes. The categories are buttons that
  scroll there, and `ctrl-pagedown` and `ctrl-pageup` step through them.
- **The most recent first.** What was picked in this window since it
  opened stands first, and common ones fill the two rows behind it. It
  is kept in memory only (**proposed**): what a person reacts with is
  about them, and a file of it would need a reason. (Since D515 the
  account's most used reactions, which D516 keeps, stand behind it.)
- **`:` completes the same emoji** by short code in the composer (D410).
- **The filter** matches a name or a short code that holds what was
  typed, best first by the core's `rank`. Letters scattered over a name,
  as the palette matches them, would match hundreds.
- **By mouse**, moving the pointer names the emoji at the bottom, and a
  press outside closes.
- **The table** is the `emojis` crate, already in the lockfile through
  matrix-sdk-ui.
- **Skin tones.** One tone is in use at a time, for every emoji that has
  tones, in the grid, among the recent ones and behind a short code.
  `emoji_picker::NextTone` (`alt-t`) and the hand beside the filter go
  through the six. An emoji of two people gets it for both, and the
  mixed ones are not offered. Those new in Emoji 17 and 18 stay plain,
  since few system fonts have them yet. Which tone a person uses says
  something about them, so it is kept in memory only, like the recent
  emoji (**proposed**). A toned reaction is another key than the plain
  one on the wire, so it counts apart, as in other clients.

Reason: two lists of emoji would be two things to learn, and a newcomer
looks for a grid behind a smiling face beside the text field.

### D412. One draft per room or thread, kept sealed across restarts (accepted; the choices listed as proposed are proposed)

- **One draft per context.** The draft of (account, room) or (account,
  room, thread) is the text, its mentions and the reply target. Every
  composer of the context shows it: what is typed in one is written to
  the others at once, except into one that holds an edit, whose draft
  that waits (ME-5) takes it, or an open IME composition, which takes it
  when the composition ends. This accepts what ui-and-keyboard.md
  proposed and [Q108](open-questions.md#settled-by-a-test-or-prototype)
  tried.
- **It outlives its panel and the program.** Closing the panel keeps the
  draft; opening the room again brings it back. It is stored half a
  second after the last change, and at once when it is emptied or the
  window closes, so that a message that was sent does not come back as a
  draft. A draft given to an account is written before the account ends,
  so disconnecting a profile, moving an account to another one (D242) or
  quitting with several profiles connected (D240) loses none.
- **No layout has drafts of its own.** A room shows its draft in
  whichever layout is open. This replaces D480's line that the previous
  layout keeps the drafts its panels had; it still keeps a question
  about sending one, and until that is answered no other panel sends it.
- **What is stored.** The draft, never the text of an open edit: while
  one is open, the draft that waits behind it. Not a slash command's
  reply, an attachment or a caption.
- **Where.** In the account's own store, as one value sealed under the
  account's key for this purpose alone, as the thread memory is; the
  SDK's custom values are not encrypted by it. It holds room, thread,
  event and user IDs, inside the seal only. It goes with the account's
  data when the account is removed. Nothing of it is sent, and the logs
  say only that a write succeeded or not.
- **What was typed stands.** A stored draft that arrives after typing
  has begun is dropped. A reply target whose message is not loaded is
  kept, and set once the message is (**proposed**). Until then the
  composer says so and does not send, since the message would go out as
  no reply; `escape` drops the reply target.
- **A forwarded text goes behind it.** D252's text waits until the
  account's stored drafts are read, as it does for the room's settings,
  so that neither takes the other's place.
- **It is sent once, and as what it is.** The draft and its reply target
  stay until the message is queued. Meanwhile no panel of the room sends
  it again, nor while another panel asks about sending it. A reply to a
  message another account's keys decrypted asks before it is sent (D46),
  also where a stored draft brought it back, and again once no panel
  showed the draft.
- **When it goes.** With its message queued, with its text deleted, with
  the account, and at the next start where the account has left the
  room, since no composer would show it there. A write that failed is
  tried again after five seconds. At quit GPUI gives the last writes 200
  ms in all, so they are best effort.

Reason: a draft lost to a closed tab or a restart is lost work, and two
drafts of one room in one window overwrite each other once stored.

### D420. The status bar says where you are, what just happened and how each account is, and every part of it can be clicked (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for work on the status bar, by the design
mockup ([design/mockups/workspace.html](design/mockups/workspace.html))
and by what the status bars of VS Code and Zed do. Until then a message
stayed until the next successful edit, a refusal long after its cause
was gone; the bar was text that took no click; it named the region and
the account's whole user ID in one string; and it said `direct` for
every account and drew internal names such as `soft_logged_out`.

- **Two ends**, as in both editors. At the left what belongs to the
  focused panel: its view's name in the accent, then the room and the
  account that acts there, then up to three keys that lead on. At the
  right what belongs to the whole window: "Do not disturb" while it is
  on, and the accounts.
- **A message takes the room and the keys' place, then leaves**
  (**proposed**). How long it stays grows with its length, from 6 to 20
  seconds, counted while the window is the active one, so that nobody
  misses what was said while they were elsewhere. What failed stays
  until it is dismissed or something else is said. A press on a message
  dismisses it, and so does `status_bar::Dismiss`. A refusal and a
  failure carry an icon, so that colour is not all that tells them
  apart. `appearance.status_bar.keep_messages` turns the time limit off
  (WCAG 2.2, SC 2.2.1).
- **Quiet when all is well.** An account that syncs is its avatar alone.
  How accounts reach their homeservers is said for all of them once one
  of them goes another way than directly (**proposed**): "direct" under
  each of three direct accounts tells nobody anything, and beside one on
  Tor it matters. An account that does not sync says so in plain words,
  in the warning colour when something is wrong. At most six are drawn,
  and those that do not sync are never the ones left out (**proposed**);
  a count stands for the rest and opens the accounts.
- **Everything in it is a button** (D25, D200). The view's name opens
  its panel's menu, the room is shown in the room list, a key does what
  it names, "Do not disturb" ends, an account opens its menu. Each has a
  tooltip with its key, and hint mode labels it.
- **A right click hides parts**, as in VS Code and Zed: the keys, the
  accounts, or the whole bar, each a setting under
  `appearance.status_bar` and an entry of the palette. A hidden bar is
  drawn while it has a message (**proposed**), since the refusals are
  said nowhere else.
- **The core decides** how long a message stays, whether the bar is
  drawn, how an account's state counts, whether routes are said and
  which accounts are drawn (`kyubi_core::status_bar`,
  [verification.md §109](verification.md#109-the-status-bar)).
- **Left out of the mockup**: the theme's name, which is no state anyone
  watches and which the settings show. Its pills for tasks and privacy
  come with those views ([plans](plans/README.md)), at the left, after
  the keys. The buttons for the docks, which Zed has here, stay in the
  window bar.
- **The announcer is heard and not drawn.** It printed "New message from
  ..." into the bar for every message of the room on screen, where the
  message itself was already to be seen.

Reason: VS Code's guidelines for the bar
([status-bar.md](https://github.com/microsoft/vscode-docs/blob/main/api/ux-guidelines/status-bar.md),
approved 2026-12-15) ask for global items apart from contextual ones,
short labels, few items and no colours of one's own but for warnings,
and Zed lets every item be hidden from its own menu
([status_bar.rs](https://github.com/zed-industries/zed/blob/main/crates/workspace/src/status_bar.rs),
read 2026-12-22). VS Code puts the global items at the left; kyubi
follows the mockup and keeps them at the right, since the panel's name
at the left is what the keys depend on.

### D260. The thread list and the thread panel look and work like the rest (accepted)

The owner asked on 2026-12-22 for the features there are to be polished,
judged in the running app. The threads were the plainest part: the panel
and the list drew their facts as lines of text
(`subscription: unavailable`, `filter: all`), no button, no avatar, and
a click on a listed thread did nothing.

- **A strip under the header.** In a thread panel it names who started
  the thread and how it begins, with what is unread, and has buttons to
  mark it read, to follow it where the server lets the account, to list
  the room's threads and to show the room. In a thread list it counts
  the threads and holds the filter as two answers, *All* and *Mine*, of
  which the one in force is drawn as chosen. Facts that say nothing to
  the reader, such as a subscription the server does not offer, are left
  to the accessibility tree and the snapshot.
- **An entry is drawn as a message is**: the avatar and the name of who
  started the thread, in their colour, when the thread was last active,
  the text, the number of replies and the latest. A click opens it, as
  `enter` does the selected one. A thread that has left the list since
  it was drawn opens nothing, as a room in the navigator does (B162).
- **The composer is the timeline's**, with its account, its hint and its
  send button. The hint begins "Reply in the thread". It has no button
  that attaches a file, since files go to the room's timeline alone.
- **A count nobody knows is not drawn as 0.** A thread whose replies the
  account does not hold is a chip that says "Thread" (B212).
- **What was missing says so in words**: a room without threads, a
  filter that leaves none, a list that is being read or could not be.

Reason: D200's questions. Someone from another chat app looks for a
thread by who began it and what they said, and clicks it.

### D261. Every question a panel asks is one card with buttons (accepted)

Seen in the running app on 2026-12-22: before it sent, joined, left,
removed or reported something, a panel asked with a line of text that
listed the keys, such as `y leave, escape cancel`. Someone with a mouse
could not answer, against D200, and no two questions looked alike.

- **One card.** What it asks, a note in muted text where there is
  something to know, tick lines, and the answers as buttons in one row:
  the one that goes on first, *Cancel* last. Each button names its key
  while that key reaches it, and runs the same named action, so key,
  button, palette and `kyubi-ctl` do one thing (D25). `kyubi-ui`'s
  `workspace/questions.rs` draws all of them: sending as another account
  or from a preview, joining, leaving, previewing and changing a space,
  links, reports, invitations, polls, attachments, and renaming,
  removing and forgetting an account.
- **An answer that cannot be given is not drawn**: *Send* waits until
  the attachment is ready, *Other account* until there is another.
- **A tick line is pressed anywhere along it**, and `space` or its key
  does the same.
- **A press on a button leaves the keys in the field beside it**, so the
  user goes on typing.
- **A text field with the keys has its border in the accent**, the same
  in forms, filters and the log.
- A question taller than its panel scrolls.
- **The accounts view has buttons** for what its keys do: rename the
  device, sign out and remove, forget on this computer, add an account.
  An only account counts as the selected one.
- **The member list** cuts a long name with dots, and shows a power
  level only where it is not the usual one for the role.

Reason: D200's first question, and one look to learn instead of twelve.

### D262. Pinned messages are a strip of rows with buttons (accepted)

Seen in the running app on 2026-12-22: the pinned list was plain text
under a line of keys, nothing in the window opened it, and a click on an
entry only selected it.

- **A timeline's header has a button** that shows and hides the list,
  drawn as on while it shows.
- **The strip** has a title, how many are pinned and a button that hides
  it. An entry is one line: the avatar, the name in its colour, the text
  cut with dots, and when it was sent. Past seven entries it scrolls and
  follows the selection. Without any it says how to pin one.
- **A click on an entry goes to it**, as `g p` does the selected one,
  and the pointer finds a button on it that takes its pin off. An entry
  that has left the list since it was drawn does nothing (B162).
- **The message chosen last is the one unpinned.** Choosing a message of
  the timeline by pointer or from its menu ends the selection in the
  list, so *Unpin* never acts on the other (B213).
- **The pin means pinned messages alone.** *Keep open*, which had the
  same icon beside it, has an anchor.

Reason: D200. A pinned message is something to click on to get there.

### D263. A space's rooms are listed as the navigator lists rooms (accepted)

Seen in the running app on 2026-12-22: the space browser drew each room
as a line of facts
(`room Garden 7 members, joined, joined by @user:server`), with `>` for
a chevron, and a click only selected.

- **A row** has a chevron where it is a space, the avatar, the name in
  its colour, and under it in plain words how many are in it, whether
  the account is, or who may join, which *other* accounts of the user
  are in it, and its topic. That the account itself joined is said once.
- **A click does what it does in the navigator**: a room opens, a space
  unfolds in place. A room the account is not in asks to join first, as
  `spaces::Open` does, and has a *Join* button that shows it. The core's
  `join_answer` (SH-15) says which rooms have it.
- **The header** names the space, the account where there are several,
  and has buttons to add a room and to leave.
- **The tab** has the space's avatar and its name alone; where the
  group's tabs are of several accounts, the account's avatar tells them
  apart (D38). Its tooltip still names the account.
- **No picture is fetched for it**: a room has its avatar where the
  account's own lists hold the room already, and its colour and initials
  elsewhere.

Reason: D200, and one way to draw a room.

### D264. Successive messages of one person stand under one name (accepted; the choices listed as proposed are proposed)

Every message had a head line: the sender's avatar, name and user ID,
the row's notes and the time. Somebody who writes five messages in a
minute had it five times, which reads as a log and not as a
conversation. This is the part "successive messages of one sender under
one name" of *The rest of Suzuri's window* in [TODO.md](../TODO.md);
somebody who comes from another chat app expects it
([ui-and-keyboard.md](ui-and-keyboard.md#successive-messages-of-one-person)).

- **What a message without a head shows.** A message that continues the
  one above it is drawn without avatar, name and user ID. Its notes
  stay, the shield's warning among them (D135). Its time shows while it
  is pointed at or selected, and showing it changes no row's height
  (**proposed**).
- **When it continues.** It shows no quote of another message, and is no
  thread's reply shown among the room's messages. The nearest drawn row
  above it is a message of the same sender, whose name, user ID and
  avatar are drawn the same there, and the two were sent at most five
  minutes apart, in either order: the sender's server sets the time, so
  it may run backwards. A row the panel does not draw stands between no
  two messages. A drawn row that is no message, such as a day divider,
  ends the run.
- **What nothing continues.** The next message has a head under a
  thread's reply shown among the room's messages, or it would read as
  part of the thread, and under a thread's root, whose row ends with a
  line that can name another person ("3 replies, Bob: latest text").
  Such a root may itself continue the message above it. Under a reply
  with its quote the same person goes on.
- **Everything else has a head**, and so has every message of which
  something is not known, such as its time. A head too many costs a
  line; one too few can put a message under somebody else's name. The
  one exception is a message that could not be decrypted or was deleted.
  matrix-sdk-ui leaves out what it answers, so that is not known, and it
  counts as answering nothing. It still stands under a head that names
  its sender, which is known. What it shows of a thread counts as on any
  other row: a thread's line can stand under such a message too.
- **No message under another's name.** This is the property the rule is
  held to on its own: above a message without a head stands a head that
  names its sender, with nothing drawn between the two but messages of
  that sender.
- **What the rows say stays** (**proposed**). The row's accessible label
  and the snapshot name the sender and the time on every message, with a
  head or without, so nobody who reads without pixels has to look for a
  name further up (D25).
- **The core decides** which rows have a head, for the whole list at
  once (`kyubi-core::message_heads`,
  [verification.md section 94](verification.md#94-message-heads)). A row
  that gains or loses its head changes its height, so the shell compares
  the answer with the one before and has those rows measured again.

A run has no longest length: whether a very long one repeats the name is
[Q560](open-questions.md#for-the-user).

Reason: it is how people read a conversation, and it leaves more of it
on the screen. The rule looks at the row above and not at the run's
first message, so that a person who keeps writing is not named again in
the middle of what they say.

### D265. A button leads back to the newest message (accepted, extended by D521)

Seen in the running app on 2026-12-22: whoever scrolled up in a room had
`shift-g`, `end` and the wheel to come back to its end, and nothing in
the window said that newer messages were below.

- **A round button with an arrow** stands over the lower edge of a
  timeline's messages, in the middle, for as long as the panel is
  scrolled away from its end. It is `kyubi.panel.timeline.<p>.newest`
  and runs `timeline::SelectNewestRow`, as the keys do, after which the
  panel follows new messages again.
- **It takes the keys from nobody.** Pressed in the focused panel it
  leaves them where they are, in the composer most of the time.
  Otherwise the next letters typed would be bare keys on a message.
- In the middle it is clear of a message's own buttons and of the
  readers, which stand at the right (D206, D185).

Reason: D200. Every chat app has this button, and a room left scrolled
up looks like a room where nobody answers.

### D266. Addresses in a message are links, "/me" reads as an action, and a message of only emoji is large (accepted; the choices listed as proposed are proposed)

Most clients send a web address as it was typed, in a message with no
`formatted_body`, and leave it to the reader's client to find it. Kyubi
drew a link only where the sender's client had marked one up (D136), so
most addresses that people send could be neither clicked nor opened by a
key. An `m.emote` ("/me waves") was drawn like any message, "waves", as
if the person had said so. And a message of one emoji stood in the size
of text. All three are what somebody who comes from another chat app
expects.

**Addresses.**

- **What is an address.** `https://` or `http://`, in any ASCII case,
  where no ASCII letter or digit stands right before it, followed by an
  ASCII letter or digit, or by a character beyond ASCII that neither
  ends an address nor is given back at its end. Nothing else is one: no
  `www.`, no bare domain, no IPv6 address in brackets and no mail
  address (**proposed**; Matrix IDs are D269's). Most of them would need
  a guess at what was meant, and a wrong guess sends somebody to a
  server that the message did not name.

- **Where it ends.** Before the first of these:
  - white space and control characters, `<`, `>`, `"`, the backtick,
    `{`, `}`, `|`, the backslash and `^`, none of which an address
    holds;
  - characters that draw nothing, or nothing of their own: U+00AD,
    U+061C, U+115F, U+1160, U+180E, U+200B to U+200F, U+202A to U+202E,
    U+2060 to U+206F, U+2800, U+3164, U+FEFF, U+FFA0, U+FFF9 to U+FFFB
    and U+E0000 to U+E0FFF. An address that holds one reads as another
    address. The list is closed: Unicode has more such characters, and
    some that emoji and Persian words need are in it;
  - the punctuation of Japanese and Chinese text, U+3000 to U+303F and
    the full-width forms of ASCII punctuation (U+FF01 to U+FF0F, U+FF1A
    to U+FF20, U+FF3B to U+FF40, U+FF5B to U+FF65), since such a text
    puts no space between an address and the sentence's end;
  - a `)` or `]` that closes no `(` or `[` of the address, each kind
    counted by itself. So "(see `https://example.org/a_(b)`)", without
    the code marks, links `https://example.org/a_(b)`, and Markdown that
    a client sent as plain text, `[words](https://example.org)` or
    `[https://example.org](https://example.org)`, links each address
    without its bracket.

  Letters beyond ASCII belong to an address, as in the article of
  another language's encyclopedia.

- **What its end gives back to the sentence.** From its end, again and
  again: any of `?`, `!`, `.`, `,`, `:`, `;`, `*`, `_`, `~`, `'` and
  U+2026, and the quotation marks U+00AB, U+00BB, U+2018 to U+201F,
  U+2039 and U+203A. Inside an address each of them stays, as the
  apostrophe of a title does. GitHub's rule for bare addresses is the
  model; it gives back `)` at the end alone and knows ASCII quotation
  marks only.

- **What is drawn.** The address as it stands in the text, so that what
  is read is where it leads. The rest of the text, line breaks and
  repeated spaces included, is drawn as before.

- **Where.** In a message's plain text, and in the text of a formatted
  body outside `a`, `code` and `pre` elements. An address that a
  sender's markup divides is not put together again: its first part is
  an address or not as it stands. The same goes for every place that
  draws a message's text: a thread panel, the pinned list and the event
  panel, read only as they are (D136).

- **What follows it.** Nothing by itself: no request, no preview (D16).
  The question before it opens names the whole target, so an address cut
  short by a character that draws nothing does not lead anywhere unseen.
  The link is one like a marked-up link in every respect: a `matrix.to`
  address is drawn as a mention or a room's link (HS-3), a message with
  thousands of addresses is shortened like any formatted body (HS-5),
  and what the sanitizer keeps (HS-2), what the account's route forbids
  (LA-1 to LA-11), its hint key and its menu are the same.

**Actions.** An `m.emote` is drawn with an asterisk and its sender's
name, in the sender's colour, before its text: "* Mika waves". Its head
stays as on every message, since the head says who it is by user ID
(D123) (**proposed**). Its label says the same words.

**Only emoji.** A message without formatting whose text is one to ten
emoji, with nothing beside them but white space, is drawn at twice the
text's size (**proposed**, the number and the size). What is an emoji is
what Kyubi draws as one in a text (EP-4), counted by grapheme cluster,
so a family is one and a digit is none.

**The core decides** where the addresses are, which text of a formatted
body is looked through, and whether a text is only emoji
(`kyubi-core::message_text`,
[verification.md section 112](verification.md#112-message-text)). The
shell reads the characters, their Unicode properties (EX-3) and the
parsed HTML, and draws.

Reason: an address that cannot be opened is the most noticeable thing
missing from a message, and the rule is worth proving because a link
that ends one character late, or swallows the words after it, leads
somewhere else than it reads.

### D268. The screen says what is loading, and what a restart cannot bring back stays away (accepted)

Seen in the running app on 2026-12-22, in the first seconds after a
start and after a restart.

- **A list that has not come yet says so.** Before its first sync an
  account's rooms read "Loading rooms…", where "No rooms here" stood. A
  timeline with no row yet reads "Loading messages…", or, offline and
  while waiting for Tor, "This loads once the account is online": a room
  with no messages still has its start, so no row at all means that none
  has come. These words, and "No rooms here", come in after 0.4 s, so
  that a list the store fills at once does not flash them.
- **Source and event panels do not come back after a restart.** Each
  shows one message, which the saved layout does not name, so all that
  came back was a tab that said "Unavailable view" and could only be
  closed. The loader now leaves them out, as it does the panels of an
  account that is gone (D110), and the file still counts as loaded as
  written. Space browsers and views this build does not know keep their
  placeholder: closing one is the user's to decide. (For space browsers
  superseded by D490.)
- **The source panel has a "Copy source" button**, with its key on it,
  and says how a message was encrypted in the words of its shield
  (D135), with the SDK's code after them.
- **A new tab lists places as the quick switcher does** (D370), under a
  framed field and no wider than it can be read across: with avatars,
  what is unread and, in a window of several accounts, whose it is.
  Rooms that arrive after the views were listed take the selection, as
  long as nobody chose an entry.
- **The key hints say the command palette's words** for an action, not
  the notes of the code that defines it.
- **A bottom dock that nobody has sized opens at two fifths of the
  window at most**, and at 8 lines at least. D155 gave it 16 lines in
  every window, which in a low one left the conversation a third of the
  height or none. It still gets 16 where there is room, and D155 stands
  otherwise.

Reason: D200. An empty list that says "none" while it loads is wrong,
and a tab that can only be closed is a chore after every start.

### D490. A space browser comes back after a restart (accepted)

2026-12-23. Supersedes what D268 says of space browsers. The saved
layout named a space browser's account but not its space, so each one
came back as a tab that said "Unavailable view" and could only be closed
(B463).

- **The file names the space** by its room ID, in the `room` field that
  every room panel has, inside the sealed layout file. The file's format
  and version stay the same: a build from before this one reads such an
  entry and shows its placeholder.
- **It comes back as a room panel does**: the account is asked, alone,
  whether it still has the space (D11). If it has, the browser opens
  under the same panel and asks the homeserver for what the space holds,
  as opening it by hand does. If it has not, the panel closes.
- **While spaces are off for the account**, or not known to be on, the
  panel waits and says so, as a thread panel does for threads.
- **What is not named stays away**: a browser of a space the account is
  not in, known only by an address someone sent, and an entry from an
  older file. The loader leaves both out, as D268 has it for source and
  event panels.

What it shows the server: one request for a space's rooms after a start,
for each space browser left open, from the account that had it open.

### D491. A dock's button always shows or hides the dock (accepted)

2026-12-23. In a window too small for a dock beside the centre's least
size, the dock yields: it is drawn over the centre, and only while it
has the focus (LT-23). The dock's button in the window bar, its key and
the *Show the dock* entry of its menu changed only the stored
visibility. In such a window, and for an auto-hide dock in any, nothing
on screen changed with them, and the button was lit for a dock that
nobody saw (B493). A newcomer with a small window could not open the
room list with the mouse.

`workspace::ToggleDock` now goes by what is drawn:

- **A dock that is not drawn is drawn.** With no group zoomed it is
  shown beside the centre where there is room, and the focus stays where
  it is, as before. Otherwise it gets the focus: that ends a zoom and
  draws the dock, over the centre where it has no room or is an
  auto-hide dock.
- **A dock that is drawn goes away**, and so does one whose group fills
  the window by a zoom, which ends the zoom. A dock that stands beside
  the centre, or would without the zoom, is hidden. An auto-hide dock,
  and one that yields, hands the focus back to the centre and keeps its
  stored visibility: an auto-hide dock stays one, and a dock that
  yielded comes back beside the centre once the window has grown.
- **A press speaks of its own dock.** A left dock that comes in can make
  the right one yield, by LT-23's order; the right dock's button brings
  that one back.
- **A dock with no panel** has nothing to draw, and the press is
  refused.

The button is lit, and the menu says *Hide*, exactly while the dock is
drawn. A dock counts as drawn while one of its groups fills the window
by a zoom. The core decides which of these a press is.

One thing is left as it is: a hidden dock that is looked at in a window
too small for it stays stored as shown once it is put away, since the
core does not remember what it was before. It comes back beside the
centre when the window grows, and one more press hides it.

Reason: D200. A button that does nothing one can see is broken, whatever
it did to the layout.

### D492. Notices are fainter, and a menu points at what it is for (accepted)

2026-12-23. The owner asked for both.

- **The text of an `m.notice` is drawn in the muted text colour.**
  Programs send notices, and they are read less closely than what people
  say. Links, mentions and colours the sender chose keep theirs. In a
  high-contrast theme the muted colour is as readable as that theme asks
  (D400), so nothing is lost by it.
- **A context menu has a tip on the edge that faces what it is for**,
  which ends where the menu was asked for: at the pointer, or on the
  selected thing when a key opened it. The menu stands right of that
  place, else left of it, else under it, else over it, whichever is the
  first with room for the whole menu and its tip. Where no side has
  room, it stays inside the window and has no tip.

### D493. The focused group may go without a frame, or dim the others (accepted)

2026-12-23. The owner asked for both. `appearance.focus_border` gets two
more values beside `room`, `accent` and `neutral` (D117, D141):

- **`off`**: no group has a frame. The tab bar's colour and the status
  bar still say which group has the focus.
- **`dim`**: no group has a frame either, and while a group of a split
  centre has the focus, the centre's other groups are drawn dimmer. With
  the focus in a dock nothing is dimmed: no group of the centre is the
  one to look at then, and dimming all of them would say that nothing
  there can be read.

In a high-contrast theme nothing is drawn faint (D400), so there `dim`
draws the frame in the theme's `accent` instead and dims nothing. `off`
stays off: the user chose it by name.

A group is dimmed by a veil of the panel's own background over it at 35%
(**proposed**), so colours lose strength evenly. Text on it keeps a
contrast of 5.3:1 or more (computed 2026-12-23 from the light and the
dark theme), and the muted text about 3:1, which is under the 4.5:1 it
has elsewhere: a dimmed group is one the user is not reading, and a
high-contrast theme dims nothing. The veil takes no press and has no
node in the accessibility tree.

### D494. The title bar has back and forward buttons, and the profile's name in its colour (accepted)

2026-12-23. The owner asked for all three.

- **Back and forward stand right of the profile switcher.** They do what
  the mouse's side buttons do (D205): `workspace::JumpBack` and
  `JumpForward`, through the panels that had the focus.
- **Their keys are the system's own, in every preset and in text too**:
  `alt-left` and `alt-right` on Windows and Linux, as browsers and file
  managers there have them, and `cmd-[` and `cmd-]` on macOS, as Safari
  and Finder do. On macOS `alt` with an arrow moves by word in text, so
  there the arrows work only outside text. They serve a keyboard on
  which `[` needs `alt`, as the German one does. The vim-like preset
  keeps `ctrl-o` and `ctrl-i` beside them. This replaces D205's rule
  that `alt-left` and `alt-right` are kept outside text.
- **A jump from a text field leaves the draft there and puts the caret
  in the composer it arrives at**, so that typing goes on. While a
  dialog or another layer holds the keys, a jump is refused and says so.
- **A button that leads nowhere is grey**: back at the first place, and
  forward at the last.
- **The switcher's button is the profile's name on a tint of its
  identity colour**, with a border and text of that colour, as the mark
  of an encrypted room is drawn. The square with two letters that D240's
  button had looked like the picture of an account, which a profile does
  not have. The switcher's list draws its names the same way.

### D495. A mark for the row the keys are on, only while keys are used (accepted)

2026-12-23. In the navigator and the inbox the keys move a selection
that is not the room that is open, so the row they are on needs a mark
of its own. It was an outline in the `focus_ring` colour, drawn after a
click too. The owner found it distracting and agreed to this instead, on
the condition that it cannot be taken for the bars drawn elsewhere:

- **The mark is a small wedge at the row's left edge that points at the
  row**, in the `focus_ring` colour. Every bar in the window says whose
  a thing is, in that thing's identity colour: the open room's row, the
  space shown, a room's header, a composer. The wedge differs from them
  by its shape and by its colour. On the row of the open room it stands
  past that row's bar, so both can be seen.
- **It is drawn only while the list has the focus and the last input was
  a key.** A press or a move of the mouse takes it away, and the next
  key brings it back. The selected row keeps its quiet background either
  way.
- **A text field has its outline only where a key put the focus there.**
  After a press of the mouse the caret says enough, and what is typed
  then does not bring the outline. Where the app moves the focus itself,
  the input that made it do so counts.
- **A high-contrast theme keeps the full outlines**, of the row and of
  the field, whichever input was last (D400).

A screen reader is told the row the keys are on in every case. Lists in
which the selected row is filled in the `selection` colour, and nothing
else is, have no wedge: the fill is their mark.

### D496. A tab carries its account as a badge, and its bar is the room's colour and then the account's (accepted; the sizes are proposed)

2026-12-23. The owner asked for both. A group whose tabs are of more
than one account showed the account's avatar beside the room's (D92),
two pictures of one size of which neither said which was which.

- **The account's avatar is a badge on the lower right corner of the
  room's**, or of the person's or the space's the tab shows. It is 11 px
  on a picture of 18 px, reaches 4 px past the corner, and a gap in the
  tab's own colour keeps the two apart. It has one letter where the
  account has no picture: two are unreadable at that size.
- **The bar over the shown tab is split in the middle**: its first half
  in the room's colour, its second in the account's, with a switch of
  its own, `appearance.identity_colours.tab_account_indicator`, on by
  default (D116). With it off, or before the account's user ID is known,
  the whole bar is the room's.
- **Only where the group's tabs are of more than one account**, as the
  avatar was: elsewhere every badge would be the same.

"On screen" and the thread's strip show the account alone and keep its
whole avatar. The inbox shows both side by side and is to take the same
badge (`TODO.md`).

### D497. A member's identity is told in their profile, not under the member list (accepted)

2026-12-23. The member list ended in a line about the identity of the
selected member, such as "Identity not verified by this account". The
owner did not know what it was about, since it named nobody and stood
far from the row it meant. It is gone, and with it the command that read
it and the snapshot's `identity` of a members view (automation protocol
61). The person panel (D440), one click away, says it in a sentence that
names the person and follows each change by itself. The list never told
that a verified person's identity had changed; the person panel does.

### D269. Matrix links and names typed as text are links (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for `matrix:` links, room aliases and user
IDs typed as plain text to be links, as web addresses are (D266), in the
timeline and in the composer. This replaces D266's proposed choice that
no Matrix ID in a text is a link; D266 stands otherwise. A `matrix.to`
link is a web address, which D266 covers.

**What is one.** Three forms, each looked for only outside the web
addresses that D266 finds, so an address that holds one stays whole:

- **A `matrix:` URI**: `matrix:` in any ASCII case, with no ASCII letter
  or digit right before it, then `u/`, `r/`, `roomid/`, `user/` or
  `room/`, in small letters as the parser reads them, then an ASCII
  letter or digit, `_`, `%`, `-`, `.`, `=`, `+`, or a character beyond
  ASCII that may stand first in an address (MT-2). Bridges name their
  users and rooms with a `_` first, and Matrix clients write a letter
  beyond ASCII with `%`. The ID of a room of
  [version 12](https://spec.matrix.org/latest/rooms/v12/) is a hash in
  URL-safe base64, so one in 64 starts with `-`, which a URI holds as it
  is: `matrix:roomid/-AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcdeE`. The
  other three may stand first in a user ID. The sigils `@`, `#`, `!` and
  `$` may not: a URI leaves them out. It ends as an address does (MT-3,
  MT-4), or before a web address that starts in it, and something must
  be left of it after the type.
- **A user ID**: `@`, then one or more of the ASCII letters and digits
  and `.`, `_`, `=`, `-`, `/` and `+`, then `:` and a server name.
- **A room alias**: `#`, then one or more characters other than `:`,
  `,`, `(`, `)`, `[`, `]` and those that end an address (MT-3), then `:`
  and a server name. Letters beyond ASCII are part of one, and so is a
  second `#`, as in the aliases of a bridge.

Before the `@` or `#` stands no ASCII letter or digit and none of `_`,
`.`, `-`, `+`, `/`, `=`, `%`, `&`, `@`, `#` and `:`, so neither a mail
address nor part of a path is one.

**A server name in a text** (**proposed**) is two or more labels of
ASCII letters, digits and `-`, divided by single dots, each starting and
ending with a letter or digit, the last one starting with a letter and
having two or more characters; and then, if they follow, `:` and one to
five digits that no other digit follows. It is as long as the text
allows, so the full stop that ends a sentence stays outside. What
follows it does not matter, since a Japanese sentence goes on without a
space; so a server's name written with letters beyond ASCII can be cut
short, and the link then holds what is drawn as one and leads there. A
server without a dot in its name, and one named by an IP address, is no
link when typed as text: `#todo:fix` and `#3:4.5` are more often
something else. Nor is one whose last label has a single character, so
`@5:30p.m.` and `#note:e.g.` are no links; no public top-level domain
has only one (none of the 1,446 in the ICANN part of the
[Public Suffix List](https://publicsuffix.org/list/), read 2026-12-23).

**Where it leads.** The core's parsers decide last: a `matrix:` URI that
`MatrixUri::parse_link` refuses, and a name that `UserId::parse` or
`RoomAlias::parse` refuses, is drawn as text, with all that stands in
it. A comma ends no URI, as it ends no address, so two URIs with a comma
and no space between them are one, which the parser refuses unless the
second stands in the query of the first. The target of a URI is its text
as it was typed. The target of a name is the `matrix.to` link that
`format_matrix_to` writes of it, so what follows is a Matrix link's
(HS-3, LA-8 to LA-10): it opens in Kyubi, a room the account is in at
once, and otherwise after the question whether to join it or start a
chat. Nothing is asked of a server before the answer.

**What is drawn.** The text as it was typed; a user ID in the shape of a
mention. It mentions nobody: who is notified is what the sender's
message says, not what its text looks like.

**While writing.** The composer draws web addresses, Matrix links and
names in the colour of links wherever the message will show one, outside
code and whether or not Markdown is on. A user ID typed by hand stays
text when it is sent and notifies nobody.

### D430. The inbox: unread rooms and what notified, in one tab of the bottom dock (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for a notification centre or inbox,
probably as a tab of the bottom dock. The views table of
[ui-and-keyboard.md](ui-and-keyboard.md#views) had held a
"Notifications" view since the first design, with keys and no
description, and nothing was built: a desktop notification that was
missed was gone.

- **One view, `Notifications`, titled "Inbox".** It opens as a tab of
  the bottom dock, as the log does, and can be moved anywhere (D17). It
  covers the accounts of the window's profile and no other (D134).
- **Grouped by room** (**proposed**). Each (account, room) with
  something unread is one group: a line for the room, with its account's
  marker, its counts and a button that marks it read, and under it the
  messages that notified, newest first and at most five. A room two
  accounts are in is two groups, as in the navigator (RL-3), but one
  message is listed once, under the account that received it first, or
  the first that it mentions. A room the user has muted is not listed,
  for good or for a while (D340); after a mute that ends, what the room
  got in the meantime is listed.
- **Invitations are listed first**, each a line that opens the
  invitation's own page (D280). The inbox does not answer them.
- **What is listed** is what kyubi would notify of if desktop
  notifications were on: the push rules, the thread rules, the account's
  mute and the rule on one's own other accounts decide, as for a
  notification. "Do not disturb" and `notifications.enabled` do not
  count, since what they hold back is what one looks for here.
- **Filters** (**proposed**): everything, mentions, direct messages,
  threads, invitations. "Show read" adds the messages already read.
- **Kept in memory only.** The messages are those that arrived while
  kyubi ran, the newest 500 (**proposed**). A room that was unread
  before that is listed with its count and its latest message, from the
  account's own room list. Nothing is written to disk, nothing is asked
  of the homeserver, and a message that is deleted leaves the inbox.
  Whether to keep them over a restart is
  [Q730](open-questions.md#for-the-user).
- **Looking marks nothing read.** Opening a room from the inbox is
  opening a room: the focused timeline sends its receipt as ever.
- **Going through everything unread** needs no view of its own:
  `notifications::OpenNextUnread` opens the first unread room that is
  not the focused one, mentions first, from anywhere.
- **The core decides** (`kyubi_core::inbox`,
  [verification.md §110](verification.md#110-the-inbox)) what is listed,
  which messages count as read, the groups and their order, where the
  selection goes when a row leaves, and which room is next.

Reason: with several accounts live at once, "what did I miss" has no
other answer than opening each account in turn. The homeserver's
`GET /notifications` would give a longer history, but it cannot see
mentions in encrypted rooms, and few clients ask for it, so asking would
set kyubi apart (D23).

### D431. A room is marked read from a list, without opening it (accepted; the choices listed as proposed are proposed)

- **An explicit act.** `notifications::MarkRead` sends a read receipt
  for the room's newest event the account holds, through the group's own
  account. It is public, private or kept on this computer only as
  `privacy.receipts.send` resolves for the room (SA-9, D522), as an
  automatic receipt is.
- **For the whole room, threads too** (**proposed**), since the user
  says they are done with the room: the receipt is unthreaded, which
  covers its threads by the specification. It names the newest event
  outside threads, because matrix-sdk 0.20.1 looks for it among those
  alone and would keep the room's count for one that names a reply. Each
  thread with a later reply, and each that has a message in the inbox,
  gets a receipt of its own, since that SDK counts a thread as read by
  its own receipts alone. An older thread the inbox holds nothing of
  gets none, and such a client may go on counting it.
- **A room and its threads can go two ways** (**proposed**), since a
  setting for threads may differ from the room's (D522). An unthreaded
  receipt would then speak for the threads too, so the room's is one for
  what stands outside threads (`main`), and each thread goes as its own
  setting says. Where only a reply could be named for the room, its
  receipt is kept on this computer.
- **Up to the moment it is asked for.** What the receipts name is chosen
  when the user confirms. A message that arrives after that stays
  unread, however long an account waits for its turn, and nothing leaves
  the inbox that no receipt covers.
- **Marking all** (**proposed**) asks first, because a receipt cannot be
  taken back, and names how many rooms and accounts it covers. It covers
  the unread rooms the filter shows, and no invitation. The accounts
  follow one another, each once the one before is done and the core's
  fan-out gap is over (D11), and the rooms of one account go one at a
  time.

Reason: a list of unread rooms that can only be emptied by opening each
one is a chore, and is what users of other clients ask to be spared
([element-web 13859](https://github.com/element-hq/element-web/issues/13859)).

### D432. A room whose sync was cut short is asked for what was missed (accepted; the numbers are proposed)

2026-12-22. The room list asks for each room's newest event only
(`timeline_limit` 1, matrix-sdk-ui 0.20.1), so of several messages that
arrive between two sync answers in a room no panel shows, kyubi heard of
the newest alone. The ones before it, mentions too, raised no
notification and were not in the inbox (B376).

- **The sign is the answer's own.** A room's part of a sync answer
  carries `limited` where there were more events than it holds, and
  [MSC4186](https://github.com/matrix-org/matrix-spec-proposals/pull/4186)
  says that the client should then paginate. It is said of encrypted
  rooms too, and needs no count. Tuwunel, tried on 2026-12-22, says it
  only where something was missed.
- **What is asked** is the room's older messages from there on, through
  the account's own client: `GET /rooms/{roomId}/messages`, the request
  that scrolling up makes, by the SDK's event cache, which keeps the
  answer. At most 30 events a request and 3 requests for one gap. The
  search ends where the oldest event of an answer is one the session
  heard of before, where the room starts, and where a whole answer is
  older than the session.
- **When.** Only after the session's first sync, only where the newest
  event is new to the session and not older than it (NT-16), only in a
  room of which the session has heard before, and not in one known to be
  muted. The first part of a room says nothing of a gap: a room just
  joined has a history that nobody missed. As for mutes, a room whose
  mute is not known yet is asked, since the push rules still decide. A
  server may send a room again as cut short after a pause in the
  connection, and nothing was missed there.
- **One gap at a time in each account**, the others waiting in the order
  heard, so that a wake from sleep does not ask for every room at once.
  A request that fails gives up its gap and those that waited then: the
  next burst asks anew. Where a server is overloaded, matrix-sdk tries
  again by itself before the request counts as failed, for up to 15
  minutes with growing pauses, as when the user scrolls up.
- **What was missed** is every event of the answers that the session had
  not heard of, those behind a known one too. A room can be cut short
  again while its request waits, and the server's order of a room's
  history is not the order in which a sync brought it, so a known event
  says nothing of those behind it. Not missed is what lies before the
  first event of the room that the session heard of, which may be the
  user's own joining, and what the account's read receipts cover, from
  any device.
- **It is then heard like the rest**, oldest first and before the
  newest, which waits for it for ten seconds at most. No other room
  waits. What was deleted by then is left out. The push rules run on it
  here, on the decrypted text, and NT-10 to NT-16 say what is reported.
  A message whose key is not here yet is heard of as an encrypted one,
  as before.
- **Why not a longer list.** `with_room_list_timeline_limit` would raise
  the limit for every room of every sync. It makes the first sync
  larger, sets kyubi's requests apart from the SDK's default ones (D23),
  and a longer burst is still cut.
- **What it shows the server.** That the account's client asked for a
  few older messages of a room shortly after a burst, without the user
  opening it. The SDK does the same by itself where a client turns its
  automatic back-pagination on, with as many events a request. Kyubi
  leaves that off (D175), since it asks in rooms that missed nothing
  too.

### D433. The inbox lists messages, by what would have notified (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for three changes to the inbox of
[D430](#decision-records): it lists the single messages that would have
notified, and not just rooms; opening one goes to that message; and
"All" follows what each room is set to notify of. This record replaces
D430's rules on what a group is and when a room has one. The rest of
D430 and all of D431 stay.

- **A row is a message.** A room's own line is the heading of its
  messages. A room has one only where it has a message to list, an
  invitation, or messages not looked through yet
  ([D434](#decision-records)). A room that is unread only by messages
  that would not have notified is not in the inbox: the navigator marks
  it.
- **"All" is everything that would have notified**, in whatever room. It
  is the notification decision's own answer, without what only holds a
  desktop notification back ("do not disturb", quiet hours,
  `notifications.enabled`). So a room that notifies of mentions alone
  lists its mentions, and one that notifies of every message lists every
  message. The inbox has no setting of its own for this. When the room
  is set to notify of less, what no longer notifies leaves the inbox. Of
  a room set to mentions alone, what stays is a mention, a message that
  a push rule of the user's own on its words lets through, and a reply
  that `threads.notify` lets through, as decided when the message was
  heard (**proposed**).
- **Five messages, then the rest on demand** (**proposed**). Under a
  heading stand the newest five messages the filter wants, and where
  there are more, a row that says how many and shows them.
- **Newest first by the messages' own times**, since messages found
  after a start arrive later than newer ones. A room stands by its
  newest listed message, and by its own latest activity only where it
  lists none (**proposed**): other activity in it is no news here.
- **Of the 500 kept, the read ones go first** (**proposed**). When one
  more arrives, the oldest read message goes, and an unread one only
  where none is read.
- **What reads a message** is a read receipt of the account's that
  covers it, or something later that it sent in the same place, from any
  device: a message, a sticker, a poll, a reaction. Joining the room
  reads what was said before, the invitation with it. Another state
  event of its own, such as the change of its profile that a client
  sends to every room, reads nothing, and neither does a message or a
  reaction that the account has deleted: which thread it stood in is
  gone with its content (**proposed**). The SDK's counts have no say.
  D430 compared a message with the number of notifying ones, which holds
  only where the inbox and the SDK agree on what notifies, and only for
  what the SDK has in memory.
- **"Mark all read"** covers the rooms the inbox shows, as in D431, and
  so no longer a room that is unread by other messages alone.
- **The number on the button** is that of the unread messages held, with
  the invitations. A room of which nothing is known but that older
  messages may wait counts nothing, since nobody knows how many
  (**proposed**). For the same reason "next unread" does not go to such
  a room for that alone.
- **A heading opens a message too**: the newest unread mention under it,
  or else its newest message. Only where no message is held does it open
  the room alone.

Reason: "you were mentioned in this room" leaves the user to look for
the mention by hand, which is the work an inbox should save.

### D434. After a start the account looks for the messages that wait (accepted; the numbers are proposed)

2026-12-23. The first sync of a session brings each room's newest event
and its counts. So after a start the inbox knew that a room had a
mention and not which message it was, and listed the room alone. This
answers [Q730](open-questions.md#for-the-user): what waits is looked up
again, and nothing new is written to disk.

- **When.** Once, after the first completed sync of an account's
  session: when the room list has gone on from the first few rooms to
  the long list, and before it waits for news. That list holds the
  latest 120 rooms then, and the rooms further down are taken as the
  last session left them (**proposed**). What arrives later is heard as
  before, a cut sync included ([D432](#decision-records)).
- **Which rooms.** The joined rooms, not muted, that may hold a message
  that notifies and is unread. For a room that is not encrypted the
  homeserver's counts say so, as far as they are counts of what notifies
  at the room's level ([D500](#decision-records)). What it counts goes
  by its own push rules, which by default count every message, while
  most rooms notify of mentions alone. At `all`, where the homeserver
  lets every message through too, its count of what notifies is right;
  one too high only makes the look longer. At `mentions` and `quiet` its
  count of the mentions is right, where nothing else that notifies can
  be among what it counts. Something else can be where a rule notifies
  without a highlight, as the keywords do that Element Web makes unless
  it is told otherwise
  ([source](https://github.com/element-hq/element-web/blob/develop/apps/web/src/notifications/PushRuleVectorState.ts),
  read 2026-12-23), where `threads.notify` lets replies through that
  mention nobody, and where the homeserver counts no ordinary message.
  There the counts say nothing once more is counted than are mentions
  (**proposed**). They say nothing either where another client set the
  room to less on the homeserver than its level here, where it is not
  known what the homeserver counts there, where something that notifies
  here is not counted at all, and in an encrypted room, where the
  homeserver cannot see a mention. Where the counts say nothing, the
  room is looked at unless its newest event says that nothing waits: it
  bears the account's receipt, or is the account's own (D433), and the
  same event would end the look. The account's own reply in a thread
  does not say so, nor does a receipt for a thread alone. A room whose
  newest event is not known is looked at. So it is, too, for every room
  where the homeserver counts nothing in any room of the account:
  Synapse sends 0 for every room under simplified sliding sync
  ([source](https://github.com/element-hq/synapse/blob/develop/synapse/handlers/sliding_sync/__init__.py),
  read 2026-12-23). Whether it counts at all is judged by its counts in
  every room, also of messages that do not notify here. So in an account
  with a keyword that does not highlight the busy unread rooms at
  `mentions` are looked through, within the limits below; in one without
  they are passed over while no mention is counted. Rooms for which the
  homeserver counts a mention come first, then the others, the latest
  first in each, and at most 50. A muted room, for a while (D340) or by
  its level, is not looked at, but remembered as one of which older
  messages may wait (**proposed**): it is not in the inbox while it is
  muted, and says so there once it no longer is. A room muted by its
  level is remembered by its newest event alone, whatever is counted
  there. So taking many rooms off `mute` at once can list many of them
  so, though nothing in them would notify at their new level; one press
  or one receipt each takes the line away (**proposed**).
- **How.** From the newest event back through the account's event cache:
  first what is on disk, then `GET /rooms/{roomId}/messages`, the
  request that scrolling up makes. One request at a time in each
  account, after those of D432, 30 events each, and 3 for one room. A
  page that the cache reads from the disk instead counts as one, since
  the SDK does not tell the two apart before it answers.
- **Where it ends.** At the account's receipt, at the latest event that
  it sent (D433), at the room's start, or once as many messages are
  found as the homeserver counted when the room was chosen, those that
  came since left out: messages that notify against a count of those,
  and mentions against a count of the mentions, so that no other message
  that is found ends the look before the mention. A reply in a thread is
  read by a receipt for its thread or for the whole room, not by one for
  the main timeline. Where the counts say nothing, for whichever of the
  reasons above, the look ends at the receipt for the main timeline, so
  an older unread reply in a thread is not found there: to look for it
  would take every request in every such room. That holds for a mention
  in a thread too, also where the homeserver counted it: a count that
  says nothing is not used at all, but for the order of the rooms
  (**proposed**). So a mention in a thread can be passed over in a room
  whose main timeline is read, and nothing says so. For an account whose
  client does not keep threads apart, the receipt for the main timeline
  is one for the whole room. A request that fails ends the look at its
  room as if none were left (**proposed**). So does a count that is
  never reached, which happens where the homeserver counts what kyubi
  does not report, a reply in a thread that the user does not follow for
  one; the user is then offered a look that may find nothing.
- **What is found** is decided like any other message (D433) and goes to
  the inbox alone. No desktop notification is posted of it: what was
  sent before the start is reported to nobody (NT-16). One whose key is
  not here waits for it as a new message does
  ([D500](#decision-records)), and so does a listed message without its
  text; the inbox alone hears of either once it is decrypted.
- **Where it ends early**, after the 3 requests or for a room past the
  50, the inbox says under the room's heading that there are older
  unread messages, with a button that looks further back, 10 requests at
  a time (**proposed**). It is the user's act, and says so nowhere else.
  A receipt for the whole room or its main timeline that comes later
  takes the line away, where it names a message no older than the look
  went back (**proposed**). A reply in a thread that was never looked
  for is then not offered any more.
- **While rooms are still to be looked at**, the inbox says that, and
  not that nothing is unread (**proposed**).
- **What it shows the server.** That the client asked for older messages
  of its unread rooms after a start. matrix-sdk does the same by itself
  where automatic back-pagination is on. `GET /notifications` would take
  one request, but it does not know mentions in encrypted rooms, and it
  would be the only request of its kind that kyubi makes (D23).

### D435. A message is opened where it stands (accepted; the choices listed as proposed are proposed)

2026-12-23. One path, for a message of the inbox, a room's heading and a
desktop notification.

- **In the room's timeline.** The room opens and the message is
  selected. Where the timeline has not loaded it, older rows are loaded
  until it has, at most 10 pages (**proposed**), and then an event panel
  opens on it (D68), as for a link.
- **In its thread.** A reply that the room's timeline does not show
  opens its thread, and is selected there, by the same rule.
- **From a preview** nothing but the preview opens. A reply in a thread
  selects its thread's first message.
- **The receipt waits.** A room opens at its newest message, and the
  receipt follows what is drawn. So that opening one of three mentions
  does not mark all three read, the room sends no receipt while the way
  to the message is under way. After that the usual rule holds: the
  receipt goes out once the newest message is drawn.
- **If the user goes elsewhere meanwhile**, nothing is opened or
  selected, nothing more is loaded, and the room sends receipts as usual
  again.

### D436. The status bar's inbox and log buttons show their view and put it away again (accepted; the choices listed as proposed are proposed; that the log's button carries no count superseded by D814 on 2026-12-26)

The owner asked for both on 2026-12-23: a click on the inbox in the
status bar shows the inbox, also where the bottom dock shows something
else, and a click while it is shown hides the dock; and the log viewer
gets a button that does the same.

- **One rule for both.** The view counts as shown while its panel is in
  front in its tab group and its dock is on screen. Then a press puts
  the dock away. Otherwise the press does what "open" does: it brings
  the view to the front where it is, or opens it in the bottom dock, and
  gives it the keyboard.
- **The dock it is in**, not always the bottom one: a user may have
  moved the view to the right dock, and then that one is hidden.
- **Hidden docks keep their panels.** The next press brings the same
  view back as it was.
- **A dock that hides itself** is on screen while it has the keyboard. A
  press then gives the keyboard back to the centre, so that the dock
  slides away and stays one that hides itself (**proposed**).
- **In the centre** there is no dock to hide, and closing a panel there
  would lose its place, so a press only goes to it (**proposed**).
- **Named actions** (D25): `notifications::ToggleInbox`, with
  `space d n`, and `workspace::ToggleLog`, with `space d g`, both in the
  palette. `space o n`, `secondary-shift-m` and `space o l` still only
  open and focus: whoever presses them wants to be there.
- **The log's button can be hidden** from the bar's menu
  (`appearance.status_bar.log`, shown by default), since few people read
  a log. It carries no count.
- **The core decides** what a press does
  (`kyubi_core::status_bar::view_press`,
  [verification.md §109](verification.md#109-the-status-bar)).

### D437. The inbox has tabs: notifications and invitations, and later requests to join (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the inbox to be split into the tabs
"Notifications", "Invites" and "Requests", as another client has them,
with requests to join answered in the last one. This record replaces the
place that [D430](#decision-records) and [D433](#decision-records) give
to invitations.

- **A tab for each kind of thing that waits.** Messages want to be read,
  invitations and requests want an answer. In one list the few that want
  an answer drown in the many that do not, or push them down.
- **Notifications** holds what D433 lists, with its filters, "Show read"
  and "Mark all read", which are drawn on this tab alone. Invitations
  are no longer under "All", and the filter "Invites" is gone: it is the
  tab.
- **Invites** lists the invitations of the profile's accounts, the
  latest first. Two accounts invited to one room have a row each, since
  each answers for itself. Those of a muted account, and to a room that
  is muted itself, are listed too, but not counted: the tab would
  otherwise say that there is none (**proposed**). "Latest" is by when
  this device first heard of an invitation, since most homeservers give
  it no time of its own.
- **Requests** comes with the list of people who ask to join a room the
  user can let them into. Until then the tab is not drawn: an empty one
  would say that nobody asks.
- **Each tab says how many wait on it**, and says nothing where none do.
  The button in the status bar has their sum, and is marked as a mention
  only for one.
- **The tab stays** where the user left it, for as long as the window is
  open, and so do the filter and each tab's selected row (**proposed**).
  A tab is not changed on its own when something arrives: the number
  says so.
- **Keys** (**proposed**): `]` and `[` step through the tabs, the keys
  the navigator has for its own, and `}` and `{` through the filters,
  which had `]` and `[` until now. Both go round, unlike the
  navigator's: they are few, and one key then reaches each. Each tab has
  an entry in the palette. Choosing a filter by name shows the
  Notifications tab with it; a step through the filters, or "Show read",
  does nothing on another tab, which has neither. The core decides it
  all in one step over the tab, the filter and "Show read".

### D438. Being removed or banned from a room is told, with who and why (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-25 that a client say when one has been kicked
or banned, and why: many say nothing, so the reason a moderator gives is
read by everyone but the person it is for. The suggestion was the inbox,
treated like a mention.

- **An entry in the inbox.** Under the room's heading stands who removed
  or banned the account, the reason or that none was given, and when. It
  counts as an unread mention: it is under "All" and "Mentions", in the
  tab's number and the status bar's, and "next unread" goes to it. It
  stays when the room has left the navigator and over a restart, at most
  100 of them in an account, one a room, the latest.
- **A desktop notification**, as for a mention, by the same settings:
  "do not disturb", quiet hours, what a notification may show, and the
  account's mute.
- **A muted room gets the entry and no notification** (**proposed**). A
  mute says that the talk there may wait, and not that the user wants to
  miss that they are out. The entries of a muted account wait until it
  is no longer muted, as all of its messages do.
- **The room says it too.** A panel that shows the room keeps the
  messages it has, and in place of the message field stands what the
  entry says. Before, the field stayed and every message sent failed.
  "Join again" is offered after a removal, not after a ban
  (**proposed**). Whether the room lets the account in is the
  homeserver's to say, and nothing is joined without the user's press.
- **Reading it is local.** Opening the entry or looking at the room's
  panel marks it read, and so do "Mark read", "Mark all read" and
  joining the room again. No receipt goes out: a homeserver takes none
  for a room the account is not in. So another device of the user's
  shows it once more.
- **What is not told.** Leaving by oneself, from any device, and what
  another account of the same profile did, since the user knows. Either
  takes an older entry of the room out. An invitation that is taken back
  and a request to join that is turned down have their own words
  ([D280, D741](#decision-records)). Nor is a ban from a room that the
  client does not know: a homeserver may send a new sign-in every old
  one, and moderation bots ban people from many rooms at once that they
  were never in (**proposed**). Which of these a change of membership
  is, is the core's (`kyubi_core::inbox::removal`, IB-26 to IB-29).
- **A ban that is lifted** is no news of its own (**proposed**): the
  entry and the panel say that the ban was lifted since, and offer to
  join again.
- **What happened while kyubi was closed** raises no desktop
  notification, like any message from before the start (NT-16). Synapse
  sends a room one was removed from to a new connection too
  ([source](https://github.com/element-hq/synapse/blob/develop/synapse/handlers/sliding_sync/room_lists.py),
  read 2026-12-25). Tuwunel says nothing of it, and the room stood in
  the navigator as if one were in it (tried on 2026-12-25). So once a
  connection's first sync is through, kyubi asks the account's own
  homeserver which rooms it is in (`GET /joined_rooms`), and for each
  that its own store has as joined and the homeserver does not name, the
  account's own membership event there
  (`GET /rooms/{roomId}/state/m.room.member/{userId}?format=event`). The
  specification answers that for a room one has left, with who, why and
  when. At most once a minute, and at most 50 rooms each time, one after
  another (**proposed**); a connection is asked about again only where
  there was no answer or more rooms were missing. The answer is noted in
  the client's store, so the room leaves the navigator. Where the
  homeserver refuses to say, or names nobody, the entry says that the
  account is no longer in the room, and that it is not known why. With a
  homeserver that does not know `format=event`, new in v1.16 of the
  specification, that includes rooms left from another device meanwhile.
- **Kept on this computer**, sealed with the account's store key, as the
  timed mutes are: the rooms, who, the reason, when, and whether it was
  read. Neither a log nor a snapshot carries any of it.
- **What others wrote is untrusted**: the name and the reason are plain
  text, cut as an invitation's are (JL-8).
- **Before one removes or bans** somebody, the question's field says
  that the person can read the reason, and that not every app shows it
  to them (**proposed**).
- **What the homeserver sees.** The two requests above, which matrix-sdk
  does not make by itself. They say that a client checked its rooms
  after connecting, which any client may.

Reason: a room that vanishes without a word leaves the user to guess
between a fault, a room that was closed, and a decision about them.

### D440. The person panel (accepted; the choices listed as proposed are proposed; the name and the role in the room superseded by D443 on 2026-12-23)

The owner asked on 2026-12-22 for a view of one user: the avatar in full
size, the bio, the devices, the mutual rooms, in a split or a tab of its
own. It is the room info panel's (D362) counterpart for people: a panel
of (account, room, person), a navigation panel like the member list.

- **What it shows.** The avatar large, and larger on a click; the
  banner; the name in the room, and the profile's own name where it
  differs; the user ID with a copy button; the role in the room the
  panel was opened from; the status, the pronouns, the bio, the time
  where they are; whether this account has verified them; each of their
  devices and whether it can read what this account sends; and the rooms
  both are in, each of which opens. Fields kyubi does not know are
  folded behind one line (**proposed**).
- **Opening it.** A click on a sender's avatar or name, *Show profile*
  in the menu of a message or a member, the palette, and `u` on a
  message or a member open it as a tab, where every other view opens;
  `shift-u` and *Show profile to the right* open it in a split
  (**proposed**).
- **What it leads to.** The direct chat, verification, and the report of
  the user, with the actions the member list already has.
- **Profile fields** are the specification's (`displayname`,
  `avatar_url`, `m.tz`), and four that are still proposals, read under
  their stable and unstable names and never written: the biography
  (MSC4440, `gay.fomx.biography`), the pronouns (MSC4247,
  `io.fsky.nyx.pronouns`), the status (MSC4426,
  `org.matrix.msc4426.status`) and the banner (MSC4427,
  `chat.commet.profile_banner`), all four read on 2026-12-22 as open
  proposals. A biography is shown as its plain text (**proposed**): its
  HTML may name remote images. Long texts are cut (**proposed**: a bio
  at 4,000 characters and 60 lines, any other field at 256 characters
  and one line).
- **No blocking of single devices yet.** (superseded by D444 on
  2026-12-23) The panel says which devices get the account's keys, and
  offers no button to block one: matrix-sdk 0.20.1 passes over its own
  local block under `encryption.send_to = cross-signed-devices`, which
  is the default (`IdentityBasedStrategy`, `share_strategy.rs`), so a
  blocked device would go on reading
  ([Q740](open-questions.md#for-the-user)). The account's own other
  devices are a second case: one the account holds as verified gets any
  key it asks for, blocked or not (`should_share_key`,
  `gossiping/machine.rs`), and the panel says so.

The user ID and the device IDs are drawn and copied and are in no label,
accessibility ID or snapshot (D92).

### D441. What the person panel asks the server (accepted; the choices listed as proposed are proposed; *One account asks* superseded by D442 on 2026-12-23)

Asking for a profile tells the homeserver whom the user looks at, and
for a user of another server it tells that server that somebody on this
one looked. So:

- **Only the user's own action asks**: opening the panel, or its
  refresh. A panel that comes back with a saved window asks nothing: it
  shows what the store has and a *Load profile* button. Otherwise the
  other server would learn each time kyubi starts.
- **One account asks** (D11, D134): the panel's. The mutual rooms are
  that account's alone, and the panel never says that another local
  account shares a room with the person or knows them.
- **The profile** is one request (`GET /profile/{userId}`). Nothing of
  it is written to disk, and it is dropped when the last panel of the
  person closes.
- **Mutual rooms** come from the account's own store, which holds only
  the members it has met in a room that is not encrypted. When the user
  opens the panel and the homeserver offers it (Matrix 1.19, MSC2666),
  the account also asks its homeserver, which already has the answer and
  asks no other server; a refresh asks again. A room the answer names
  counts only if the account is in it itself, so a server can add no
  room to the list. A space is no mutual room (**proposed**).
- **Devices and identity** come from the account's store. A key query
  goes out only on the button that says so, and only for a person whose
  device list the account does not already keep up to date (the SDK
  follows everyone the account shares an encrypted room with). The
  action itself answers to that rule, not only the button's place on the
  screen.
- **The avatar and the banner** go through the media rules of the room
  (D190): `never` holds them for a click. That holds for a panel that
  came back with its window too. It asks for no profile, so it has no
  banner, but it draws the avatar the room's member event names, as a
  timeline draws its senders'. A picture once loaded is kept, encrypted,
  in the account's media store, where the next start finds it until the
  store makes room.
- **The core decides** what an opening asks, which rooms are mutual,
  whether a device gets the account's keys, and where a long text is cut
  (`kyubi-core::person`, verification.md section 111).

### D442. The person panel looks through every account of its profile (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the panel to show the rooms shared
with any account of the profile, each room once with badges for the
accounts in it, and to read the names of a person's devices through an
account on that person's homeserver, where there is one. They asked the
same day for the shared spaces beside the rooms. The record replaces
D441's *One account asks*, the first sentence of its *Mutual rooms* and
its *A space is no mutual room*, and lets a key query for names go out
as said below. The rest of D441 stands.

- **The profile is the boundary** (D134). The panel looks through the
  accounts of its window's profile, and never uses, names or hints at an
  account of another one. An account that leaves the profile or is
  removed takes what it gave with it at once. One that joins is looked
  through from then on, and asks its homeserver nothing until the user
  refreshes.
- **One account is the panel's** (D11), as before: the one it was opened
  from. The profile, the pictures, whether the person is verified,
  whether a device can read, and every action (message, verify, report)
  are that account's. Where the profile has more than one, the panel
  names it. Of the others it takes two things only: which rooms they
  share, and what the devices are called.
- **Shared rooms and spaces** are those of every account of the profile,
  each once, with a badge for each account in it where the profile has
  more than one: an account that is joined has its badge also where only
  another one knows that the person is there. The spaces stand in a
  group of their own, and opening one goes to that space in the
  navigator. A room opens as the panel's account where that one is in
  it, and otherwise as the first of the rail that is. A click on a
  badge, or `a` on the selected room before `enter`, opens it as another
  (**proposed**). Its name is the one that account sees. Its picture is
  asked for only where the panel's account is in the room, as that one
  sees it; where it is not, one that is here already is drawn, or the
  room's initials, so that drawing the list has no other account ask.
- **Each account asks its own homeserver** which rooms it shares, over
  its own route, when the user opens the panel or refreshes it, where
  that homeserver offers the request. So each of those homeservers
  learns that its account looked at the person. The panel's account asks
  at once and the others take turns in the queue of D332, one to five
  seconds apart. An answer that comes in pages is read to its end in one
  turn. Another account that is not syncing is not asked: the panel
  lists what its store has and says that it was offline.
- **Names of devices** come from the panel's account where it has them.
  A homeserver need not tell others what its users call their devices,
  and Synapse by default does not
  (`allow_device_name_lookup_over_federation`, read 2026-12-23). So
  where a listed device has no name and the panel's account is on
  another homeserver than the person, the panel takes the names from an
  account of the profile on the person's homeserver: the person's own
  account where that is one of the user's, then one that already keeps
  the person's device list, which asks nothing, then the first of the
  rail that is syncing. It is asked in its turn, for something the user
  did (opening, refreshing, asking for the devices). The panel says
  which account the names came through.
- **Names carry no trust.** That account's request
  (`POST /_matrix/client/v3/keys/query`) goes past its crypto store: of
  the answer only the names are read, by device ID, and only those of
  devices the panel's account lists are shown. No device is added, and
  what is said of a device does not change.
- **The account's own profile** (the person is the panel's account)
  lists no shared rooms and looks through nobody.
- **The core decides** which accounts are looked through and which gives
  the names, what each asks, how the rooms are put together and which
  account opens one (`kyubi-core::person`, verification.md section 111).

Reason: accounts of one profile may be linked by their use (D134), and
the user thinks of a person, not of the account they happened to click
from. Trust stays with one account because each has its own keys and its
own verifications: "verified" by one says nothing of the other.

Not chosen: asking through every account in the same instant, which D11
rules out; and the stores of the other accounts alone, which know only
the members they have met, so that most shared rooms would be missing.

### D443. The person panel belongs to no single room (accepted; the choices listed as proposed are proposed)

The owner found it awkward on 2026-12-23 that a panel which stands in a
split of its own, and speaks of every account's rooms, showed the
person's role in one room. They asked for the role beside each shared
room, and for the menu's *Change role* to say the role somebody has now.
The record replaces what D440's *What it shows* says of the name and of
the role in the room.

- **The role stands with the room it is of**: on each shared room and
  space, quietly for an ordinary member and clearly for a moderator and
  above. The role is one state of the room and the same through every
  account; it is read by the account the room opens as, or by another
  where that one has not read it.
- **A power level is never rounded to a name** (**proposed**). Only the
  levels that are a role's own (100, 50, and what everyone has) are
  called by it; any other is shown as its number, such as "Power 30".
  The exact level is in the tooltip and in what a screen reader hears.
- **The head is the profile's.** The name and the picture are those of
  the profile once it was given, and those of the room the panel was
  opened from until then or where the profile has none. A name the
  person has only in one room stands with that room, as "as <name>".
- **The room it was opened from** is said only where it matters: when
  the person is no joined member of it, one line says so and names it
  (invited, asking, gone, banned). A report still goes to that room's
  homeserver as before.
- **The menu of a member** says the role where it is changed, "Change
  role (now: Moderator, power level 50)", and as a line that does
  nothing for an account that may not change it. The question marks the
  role they have now among the choices, and says the level beside them
  where it is none of those.

Reason: a role, a nickname and a membership are facts of one room. Shown
once for the whole panel, they read as facts of the person.

### D444. One device of a person can be blocked, and matrix-sdk-crypto is patched for it (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for a way to block a single device of a
person, as other clients have. The coordinator settled how: with a small
patch, or another way that keeps the promise under every value of
`encryption.send_to`. It answers Q740 with its choice (c) and replaces
D440's *No blocking of single devices yet*.

- **What a block promises.** From the next message on, the device is
  given no key of the account that blocks it, in any room, whatever
  `send_to` says. It keeps what it could already read, and the person's
  other devices, or anybody else in the room, can still pass on what
  they read. Some apps do so by themselves: a client built on matrix-sdk
  gives a key its user received to that user's other verified devices
  when they ask, and puts it in the user's key backup, which those
  devices read. The question says so in plain words, and that the block
  is no secret: the device is told that it was blocked
  (`m.room_key.withheld` with the code `m.blacklisted`), as every client
  with such a block does.
- **The key changes first.** A room key the device already has is not
  used again: before the next message in each room it was shared in, the
  account makes a new one and gives it to everyone else.
- **Every way a key goes out keeps to it**: with a message; when the
  device asks for a key, one it once had included; and with the shared
  history of a room (MSC4268, Q70).
- **A block stays** until the user lifts it. Verifying the person does
  not lift it, and neither does a homeserver that leaves the device out
  of an answer and names it again later: a blocked device stays listed,
  signed out or not. A device the person signs in later is a new one and
  is not blocked.
- **A block is one account's** (D11), kept in that account's own crypto
  store with the device's other trust. In a profile with several
  accounts the question names the panel's account and offers a second
  answer: all of the profile's accounts that share a room with the
  person, those that do not know it themselves included, and do not
  block the device yet. Each of them sets its own block, at once. One
  whose store does not have the device asks its homeserver for the
  person's devices first, at a turn of its own (D332), and the panel
  says for which accounts the block could not be set and why. An account
  that still waits when the user presses again for the same device, or
  that leaves the profile, does nothing more. The person can see that
  each of these accounts blocked the device, and the question says that
  too.
- **Lifting a block** is the same button and key. Its second answer is
  every account of the profile that blocks the device, whether or not it
  still shares a room with the person. A device whose block is lifted
  has no trust set by hand; one the user had marked as verified by hand
  before the block is not so marked again. The keys go to it from the
  next message on. One that its homeserver stopped listing while it was
  blocked stays in the list until the account next asks for the person's
  devices.
- **The accounts can differ**: the panel's account blocks and another
  one that shares a room does not, or the other way round. The question
  then has a third answer that does the reverse for the others alone: to
  lift their blocks where the panel's account has none, or to set theirs
  where it has one. So no block is out of reach, and none has to be set
  first to be lifted.
- **The user's own devices are not blocked**, nor are those of a person
  who is another account of the same profile. Signing one out is the way
  to stop it. Who the person is counts when the answer is given, too, as
  an account may say it while the question stands. An account that is
  locked or paused may not have said who it is, and one can join the
  profile later, so such a block can come to be. It is shown like any
  other, and the panel of each account that set one has the button that
  lifts it. The panel of an account that does not block the device names
  the one that does and has no button, as there is nothing it could set
  for itself. An account never blocks a device of its own user, since it
  says who it is together with the rooms it shares.
- **The panel shows** a blocked device as blocked by its own account
  and, where another account of the profile blocks it, says so.
- **The patch.** `[patch.crates-io]` replaces `matrix-sdk-crypto` 0.20.1
  in the root workspace by `crates/matrix-sdk-crypto`, a copy with five
  changes, each marked "Kyubi (D444)":
  1. `IdentityBasedStrategy`, which `cross-signed-devices` is, withholds
     keys from a blocked device as the other strategies do. Upstream
     looks at the owner's signature alone, in 0.21.0 too (read
     2026-12-23).
  2. A blocked device that asks for a key gets none.
  3. An interactive verification does not turn a block into trust.
  4. A blocked device that a homeserver no longer lists is kept.
  5. Only the call that sets a device's trust by hand sets or lifts a
     block. Upstream saves a device whole from a copy it read before, so
     an answer about the person's devices could undo a block set
     meanwhile.
- **Advisories.** cargo-deny skips a crate that is a copy, so
  `just deny` asks for advisories on the vendored crates by itself
  (`scripts/patched-advisories.py`).
- **Its end.** The copy goes when an upstream release keeps all five.
  Until then a new matrix-sdk version copies the crate again with the
  same five changes, and the tests of `kyubi-matrix` that block a device
  with real keys fail if one is forgotten.
- **The core decides** which device may be blocked, which accounts the
  second answer covers, and whether a device can read
  (`kyubi-core::person`, verification.md section 111).

Reason: a button that promises to stop a device from reading must always
do so. Not chosen: offering it only under the two values matrix-sdk
honours it for, since the default is the third; and sending under
another strategy while somebody is blocked, which would change who else
can read.

### D450. A space may have a room order of its own, kept sealed (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for the order the navigator lists rooms in
to be saved as a setting, with an optional value for a space. The
setting exists since [D175](#decision-records) and is read again when an
account starts. This record adds the value of a space, and amends D175's
rule for the file a button writes where that button is the order's.

- **One setting, one more place for it.** `navigator.sort` may be set as
  narrowly as a space (max scope `space`). The value set for the
  application, a profile or the account is the account's
  **usual order**. The Rooms and Direct messages tabs always show it.
  `navigator.rows` stays as it was: one look for all of an account's
  tabs.
- **A space's value is sealed.** It is one of the account's own values
  for a room ([D146](#decision-records)): written through the account's
  actor into its `rooms.enc`, never into a settings file, since it names
  a space the account is in. The window knows the space by its key.
- **What a change is for follows from the tab** (**proposed**). While
  the navigator shows a space's tab, the button and `navigator::SetSort`
  give that space an order of its own. On the other tabs they change the
  usual order, in the file D175 names. So what is changed is always what
  is on screen, and a space the user never sorted follows the usual
  order, later changes of it included. The button's tooltip and label
  say when an order is the space's own.
- **The way back.** `navigator::UseUsualOrder` (`space n u`, the command
  palette, the menus of the order button and of a space's tab) takes the
  space's own value away. It is offered only for a space that has one,
  and refused otherwise.
- **An own order equal to the usual one is still its own.** It stays
  when the usual order changes. The interface therefore needs to know
  whether a space has a value, and not only what applies.
- **What is shown.** A change shows at once, before it is sealed. Until
  the account has answered, a second press goes on from the order on
  screen, and only the answer to the newest change counts. Refused, the
  list goes back to what the account last reported, and the status line
  says why. Before the account has reported anything, a space shows the
  usual order. Where something else decides the order over the space's
  own value (a policy or the command line), the report says so, the list
  shows what applies, and the status line says so once.
- **The tab's order is the whole tree's.** A subspace under the shown
  space is listed in the tab's order, not in one of its own: one list
  has one order, and one button.
- **An own value is the space's alone.** The settings let a space inside
  another take the outer one's value. The navigator does not show that:
  such a space has no value of its own, so its tab keeps the usual
  order. An own value may also stand in a plain `spaces` table of the
  account's file, from before D146; the way back removes only a sealed
  one, and is refused, with where the value is, when there is none.
- **Sealed settings that could not be read** ([D147](#decision-records))
  leave every space with the usual order, and a change is refused with
  the reason until they are discarded.
- **One request for all of an account's spaces.** The actor asks the
  settings store for the order of every space the account has joined,
  when it starts, when the settings change and when a sync names a space
  or the account leaves a room. So a tab opens in its own order at once.
  Nothing is asked of a server.

Which place a change goes to, what is shown before and after an answer,
and which answers and reports count are `kyubi-core`'s
(`kyubi_core::space_order`, component 113 of
[verification.md](verification.md)).

Reason: spaces differ in what order suits them, a small one read in full
and a large one looked things up in, while asking the user to choose
between "here" and "everywhere" at every press would cost more than the
rare change of the usual order from another tab.

### D451. A room's activity dot takes its colour, and the marks at a row's end line up (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for the activity dot of a room in the room
list to take a colour as a space's does ([D128](#decision-records)), and
reported that this dot and the open lock, which marks a room that is not
encrypted, do not line up from row to row.

- **The dot** of an unread room takes the room's identity colour behind
  its own switch, `appearance.identity_colours.room_list_unread`, on by
  default as `space_rail_unread` is. The dot on a folded subspace that
  hides an unread room takes the subspace's, by the same switch. Off, it
  is the muted grey. A mention's dot keeps the highlight colour and is 9
  px across against 7, as on the space rail. A count keeps its colours:
  they say whether it counts mentions.
- **One column of marks.** The dot, a count and the open lock stand in
  the middle of a column 18 px wide at the end of the row, the width of
  a count of one digit, in both kinds of row. A longer count grows to
  the left.
- **Both at once** (**proposed**). In an unread room that is not
  encrypted, the dot or the count keeps the column and the lock stands
  in a column of its own before it. So unread rooms are found by looking
  down one line. The lock moves by one column when such a room becomes
  unread; keeping an empty column for it in every row would cost each
  room's name that width. The bell of a room muted for a while
  ([D340](#decision-records)) stands in the same way before the lock.

### D452. The line under a room's name says who wrote it (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the preview rows of the navigator
(`navigator.rows` = `preview`, [D175](#decision-records)) to show who
sent the latest message, and for the account's own messages to show the
account's own display name, as others see it. This record amends D175,
whose line began the account's own messages with "You:" and named no
other sender.

- **A message has its sender before it**, "name: message". Where it has
  no text the line says what it is: "name: Image", "name: Sticker",
  "name: Poll" and the poll's question.
- **Every room alike.** The other person of a direct room is named too,
  although the row has their name already (the owner, 2026-12-23): a
  line that names nobody there would leave open who wrote it.
- **An emote begins with the name**, "name waves", in every room, so the
  name is there exactly once. So does what is told of a person: "name
  joined" for the account, "name asks to join". An invitation still says
  only that (**proposed**).
- **The account's own name** is its display name in that room, which may
  differ from room to room. The line never says "You".
- **Names come from the account's own store.** Each time the SDK's room
  list reports a room, the sender's profile in that room is read from
  the store, and no server is asked. The SDK reports a room after every
  sync that brings something for it and after its member list is read
  whole, both once the store has the new profiles (matrix-sdk-base
  0.20.1, `save_and_apply`), so a name that becomes known or changes
  shows by itself.
- **Without a display name** the line shows the local part of the user
  ID, in the monospace face and escaped as other identifiers are
  ([D124, D130](#decision-records)). Labels, the screen reader's text
  and snapshots say "A sender without a display name" instead (D92).
- **Little room** (**proposed**). The name takes at most two fifths of
  the line and is cut with an ellipsis there, so the message has the
  larger part however long the name. In a list so narrow that little of
  the message would be left, the name goes first.
- **Two people with one name** in a room are not told apart on this
  line, which has no room for it (**proposed**). The room itself shows
  the user ID beside the name (D123).
- **The inbox** shows a room's latest message by the same rule.
- **The core decides** who is named and where the name stands
  (`kyubi_core::room_order::latest_names`, RO-9,
  [verification.md §70](verification.md#70-room-order)).

Reason: the owner's request. In a room of many, a message without its
sender says little.

### D453. The navigator can always show the open room (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-25 for an option to have the navigator always
show the active room. `navigator::RevealFocused` did so once, on a
press. The [plan](plans/navigator-and-splits.md) had proposed the option
as `navigator.sync`.

- **`navigator.follow_open_room`**, off by default (**proposed**), as
  moving between two rooms side by side would otherwise take the
  navigator back and forth. It belongs to the profile, since one
  navigator shows all its accounts.
- **The open room** is the focused panel's, or from the navigator the
  one last looked at. While another view without a room has the focus,
  such as the settings or the inbox, there is none, so a second room
  beside it does not draw the navigator away. A thread, a member list or
  a search in a room count as that room.
- **When another room becomes the open one**, however that came about,
  the navigator shows it: it selects the room's row and scrolls to it.
  Where the tree it shows has a row for the room, nothing else changes.
  Otherwise it browses the room's account and a tab that has it, and
  unfolds what the room stands under, as `navigator::RevealFocused`
  does. Focus stays where it is.
- **Browsing stays possible.** The navigator goes to a room once. Who
  then looks at another space, folds the one the room is in or scrolls
  away is left alone until another room is opened (**proposed**). The
  settings or another view in front of the room and closed again change
  nothing; a room closed and opened again is shown again.
- **The room stays in sight.** Where a new message elsewhere moves the
  room's row, the list scrolls after it, if the row was in sight and
  selected.
- **It waits** while there is text in the filter or the form that
  creates or joins is open, and shows the room afterwards, so that it
  takes nothing away that the user is typing. It waits too while the
  navigator is not on screen, and until the account lists the room and
  has told its spaces, as at a start.
- **Ways to it:** the settings, a right click on the button that shows
  the open room, the palette, and `navigator::ToggleFollow`
  (`space n a`). The button looks pressed while the option is on.
- **Of several rows of one room** a reveal selects the one nearest to
  the selection, so a room selected under one subspace stays there, and
  the first one in a tab just browsed (**proposed**).
- **The core decides** (`kyubi_core::navigator::follow` and `row_of`,
  NV-8 and NV-10 to NV-13,
  [verification.md §22](verification.md#22-account-markers-and-selection-moves)).
  [D824](#decision-records) is built with it (`kept_row`, NV-9): with
  the option on or off, the selection stays on its room when the list
  changes.

Reason: the owner's request. Editors have the same option for the open
file
([VS Code, `explorer.autoReveal`](https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/files/browser/files.contribution.ts),
read 2026-12-25), and the open room is easily lost in a long list or
another space.

### D460. A slash command is read as a shell command with `getopt_long` flags (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for the slash commands people expect, made
for power users: flags in the style of `getopt_long`, bulk actions, and
tab completion, for what acts on or in the room or needs the composer.
Until then the composer knew `/poll` alone, and each command read its
own arguments. Commands of the application stay in the command palette
([D165](#decision-records)).

- **One language, read in the core.** Every command declares a table of
  its flags and arguments, and `kyubi_core::command` reads the text by
  it ([verification.md §114](verification.md#114-the-command-language)).
  The same table completes the command, names its mistakes and writes
  its usage line, so the three cannot disagree. A module's command
  declares one too.
- **Words.** The text behind the command's name splits at white space. A
  word, or a flag's value, that starts with `"` or `'` goes on to the
  same mark, white space included; inside, `\` before that mark or
  before another `\` stands for it. A quotation mark anywhere else is an
  ordinary character, so `don't` needs no care, and so is a backslash. A
  mention is one word, or one flag's whole value, whatever its name
  holds.
- **Flags.** `--reason=text` and `--reason text`; `-r text` and
  `-rtext`; `-nr text` for `-n -r text`. A long flag may be cut short as
  far as it stays the only one that starts so, and one written whole
  always counts as itself. Flags stand anywhere among the arguments, as
  GNU's
  [`getopt_long`](https://manpages.debian.org/trixie/manpages-dev/getopt.3.en.html)
  has them (read 2026-12-22). `--` ends the flags and the arguments: all
  that follows it is the message or the reason. A command that has no
  flags and no arguments, such as `/me`, reads none, so `/me -_- sighs`
  needs no care.
- **What follows the arguments.** A command takes nothing more, a
  message, or a reason. A **message** (`/me`, `/broadcast`) starts at
  the first word that is no flag and no argument, and is taken as it was
  typed, line breaks, quotation marks and dashes included. A **reason**
  (`/kick @carol spamming links`) starts the same way, and where a flag
  gives the reason too, only one of the two may be there. The table says
  what a command cannot do without, and what is missing is a mistake
  like any other. The text of `/topic` and `/roomname` is read as a
  reason is: a flag behind it, such as `--in`, would otherwise be part
  of it, and this room be changed in place of another.
- **Stricter than `getopt_long` where a slip would act on people.**
  Three readings that a shell allows are refused, each with what to
  write instead:
  - a value in a word of its own that starts with a `-`: in
    `--reason --dry-run` the second flag would become the reason, and
    the command would run for real. `--reason=--dry-run` says it;
  - a word in a reason that starts with `-` and a letter, or with `--`:
    in `/ban @carol spam --dry-run` the flag would become part of the
    reason. In quotation marks, or behind `--`, it is text. The same
    goes for a dash that a keyboard or a web page made longer
    (`—dry-run`), and for a flag behind a space that is not ASCII's,
    such as the wide one of a Japanese keyboard;
  - a flag given twice that takes one value.
- **A command is never sent as text.** An unknown name, an unknown flag
  or a missing argument refuses the whole command, keeps the draft, and
  says what is wrong and what was probably meant. A draft whose first
  word is the name of a command behind white space of any kind
  (` /ban @carol`) is refused too, where it was sent to the room until
  now. `//` sends a message that starts with a slash.
- **Names are written whole.** `/kic` does not run `/kick`. Completion
  is one key away, and a name that means one command today could mean
  two after an update.
- **What comes late takes no keys.** Some commands ask the account
  before they show their question or open a room. By then the user may
  be writing the next message, whose `y` or `enter` would agree. So a
  question takes the keys only where nothing was typed or opened since;
  otherwise the command is refused, or, where it is under way already,
  its question waits without the keys. A command leaves the composer
  once it was carried out and not before.

Reason: people who type commands already know this grammar, and one
reader for every command is one thing to learn, to complete and to
prove. The three refusals cost a keystroke; what they prevent cannot be
taken back.

### D461. Which slash commands there are, and what they may do (accepted; the choices listed as proposed are proposed)

- **In a message's place.** `/me`, `/notice`, `/plain` (no Markdown),
  `/markdown` (also where `composer.markdown` is off), `/spoiler` with
  `--reason`, `/shrug`, `/tableflip`, `/unflip` and `/lenny`. Each turns
  the rest of the draft into the message the composer sends, by the
  composer's own path (the last four put their face behind it): it
  answers the reply target, goes to the thread in a thread panel, and
  passes the send-as check, the read-only check and the draft's rules
  (D412). `/me` is `m.emote` and `/notice` is `m.notice`.
- **People and rooms.** `/invite`, `/leave` (`/part`), `/join`, `/msg`
  (`/dm`, `/query`), and the moderation commands `/kick` (`/remove`),
  `/ban`, `/unban`, `/op`, `/deop`, `/topic` and `/roomname`. The
  moderation commands only name the people and the rooms: who may do
  what, the question and the requests belong to the moderation screens'
  own path. `/broadcast` (D132) and `/poll` keep theirs too. `/msg`
  opens the direct chat and puts its message in the composer there; it
  sends nothing (**proposed**). `/join` takes `--via`, a server that
  knows a room given by its ID.
- **Several at once.** A command that acts on people takes any number of
  them, and `--in`, any number of times, names rooms, or a space for
  itself and the rooms in it, in place of the one the composer is in.
  For `/topic` and `/roomname` a space is itself alone (**proposed**).
  Everything goes through the one account of the panel, one request at a
  time. Accounts are never acted with together (D11).
- **Whom a command names.** The core tells a whole ID, a pattern and a
  bare name apart. A person is a mention from the menu or a whole user
  ID, and a room a mention or a whole address. A bare name such as
  `@carol` is refused, never guessed: two people may have it. A pattern
  such as `@*:spam.example`, where `*` is any text, stands for the
  members it matches, never for the account itself, and one that every
  user ID matches is refused. One that happens to match every member of
  a room is not: the question lists them.
- **Asking.** A command that acts on more than one person or room, or by
  a pattern, first shows a question that lists every person and every
  room, and acts on that list alone: who joins or matches later is not
  added. `--dry-run` shows the list and does nothing. `--yes` skips the
  question where every person and room was named one by one, never for a
  pattern or a space, nor where what is done cannot be undone
  (**proposed**). The moderation rules decide this, for a command as for
  a button.
- **What is not a command.** What needs no text and no list, such as
  replying, pinning or muting, has a key, a menu entry and a palette
  entry (D25).

Reason: the names are those of Element and of IRC, so nothing has to be
learned to type `/me` or `/kick`. A command that could act without the
question of the button beside it would be the way around the question.

### D462. `tab` completes a command's flags, people and rooms (accepted; the choices listed as proposed are proposed)

- **The composer's one menu** (D410) completes commands too, with its
  keys: `tab` or `enter` takes the entry, `escape` closes it.
- **What it offers** follows from where the caret stands in the
  command's table: the names of commands, the flags not given yet, with
  what each does, the values of a flag that has a fixed set, people and
  rooms. Inside a message or a reason it offers what it does in any
  message.
- **When it opens by itself.** At a `/`, a `-` that starts a word where
  a flag may stand, and at `@` and `#` as always. An empty place opens
  nothing until `tab` is pressed, so that `enter` behind a finished
  command runs it.
- **A line above the composer** says, while a command is typed, how it
  is written, with the part at the caret marked, or what is wrong with
  it so far.
- **`composer::RunCommand`** runs a line as if it were typed in the
  focused composer, for key bindings and `kyubi-ctl` (D25), and leaves
  the draft alone. `composer::StartCommand`, in the palette, puts a `/`
  in the composer and opens the menu.

Reason: a second menu for the same field would fight the first for its
keys, and a flag that cannot be found by pressing `tab` is one the user
has to look up.

### D463. A reason goes with every request that has a place for one (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that commands like `/leave` take a reason
too, and invitations. Until then `/kick`, `/ban` and `/unban` did, and
the deletion of somebody else's message.

- **Which.** In
  [Matrix 1.18](https://spec.matrix.org/v1.18/client-server-api/#room-membership)
  (read 2026-12-23) `/join`, `/leave`, `/invite`, `/kick`, `/ban`,
  `/unban`, `/knock` and `/redact` have an optional `reason`. So a
  reason can be given wherever Kyubi leaves a room or a space, declines
  an invitation, joins rooms with `/join`, invites, removes, bans or
  unbans somebody, or deletes a message. A power level, a topic and a
  name have no place for one. **Proposed:** taking back a request to
  join offers none, and the dialogs that join a room offer none either:
  `/join --reason` is for the few rooms where it matters. Accepting an
  invitation can carry none, since matrix-sdk 0.20.1 takes the inviter's
  key bundle in the same private step as its own join, which has no
  place for a reason; `/join --reason` with such a room is refused.
- **Behind a flag, the same everywhere.** Every such command has `-r`,
  `--reason`, and a longer reason stands in quotation marks. Plain text
  at the end is a reason only behind people (`/kick`, `/ban`, `/unban`
  and `/invite`), where it stands behind whole user IDs, as in other
  clients. `/leave` and `/join` refuse such text and name the flag:
  behind rooms it is as often a mistyped room, which would be told to
  everybody in the others (**proposed**). For the same reason `/invite`
  refuses a text at the end that starts with `@`, `#` or `!`, or with a
  mention.
- **In the questions.** The question before a room or a space is left,
  the one of `/leave` and `/join`, the one before a deletion and the
  invite dialog have a field for it, which starts with what the command
  was given. The keys start on the answers as before, and `r` or `tab`
  goes to the field; there `enter`, `tab` and `escape` go back, so that
  `enter` never leaves a room. In the question before a deletion `enter`
  and `escape` answer from the field too, as they do on its buttons and
  did before for somebody else's message. "Decline" goes on declining at
  once, and "Decline with a reason…" asks first, with the keys in the
  field (**proposed**).
- **Said where it is typed.** Everyone in the room can read a reason, in
  an encrypted room too, and so can the homeservers. The field and the
  flag say so. It is the user's text: it is in no log and no error, and
  a snapshot has its length.
- **Kyubi's own requests.** matrix-sdk 0.20.1, 0.21.0 and its `main`
  (read 2026-12-23) take no reason for a leave, a join or an invitation.
  With a reason, a leave is the one `/leave` request that D281 already
  sends for some rooms, under the same permit, and a join is one `/join`
  request. An invitation that shares the room's history goes out through
  the SDK first, since only the SDK shares, and then once more with the
  reason, which replaces it. Where that second request fails, the person
  is invited and the user is told that the reason did not go.

Reason: whoever stays in a room wonders why somebody left, and a flag
that works on one command and not on the next has to be looked up each
time. Two invitations are the price of keeping the earlier messages
readable for the person invited; both say the same, and a client shows
the newer.

### D464. `/calculate` and `/convert` answer in the composer and send nothing (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-25 for a command that converts units and one
that does sums.

- **What they take.** `/calculate <sum>`, also `/calc`, takes brackets,
  the usual functions and units: `2*(3+4)`, `sqrt 2`, `5 ft + 3 in`.
  `/convert <amount> to <unit>` takes `in` and `as` for `to` too.
- **The answers stand in the completion menu** (D410) while the command
  is typed. `enter`, `tab` or a click puts one in the composer in the
  command's place, and one undo brings the command back. The first is
  the sum with its answer, `5 ft = 1.524 m`, since whoever reads the
  message has not seen the question, and behind it stands the answer
  alone (**proposed**).
- **Nothing is sent.** The answer is a draft like any other, and the
  next `enter` sends it. So a sum done for oneself stays with oneself,
  and nothing new leaves the machine.
- **Where no unit is named yet**, `/convert` offers the ones people
  convert that unit to, metric ones first where the amount is not metric
  (**proposed**): `/convert 5 miles` is enough.
- **A rounded answer says so**: `1/3 ≈ 0.3333333333`.
- **A number that may mean another is refused.** A comma only groups
  thousands, so `1,5` and `0,125` have no answer but a hint to write a
  point. What cannot be put right by typing on is said while typing, and
  the rest at `enter`.
- **No currencies.** Rates would have to come from a server, which is an
  egress decision of its own (D16).

Reason: a calculator that sends its answer would publish every slip, and
one that answers in a bubble of its own makes the user copy it.

### D465. The arithmetic and the units are `fend-core`'s, and how a sum is spelled is the core's (accepted)

[`fend-core`](https://crates.io/crates/fend-core) 1.5.9 (2026-10-21,
MIT, no dependencies, `forbid(unsafe_code)`, read 2026-12-25) computes
with exact fractions and knows the units people use. It has no I/O:
random numbers and exchange rates come from handlers, and Kyubi gives it
none. Alternatives read the same day: `numbat` 1.24.0 has a language and
modules of its own around the same task, `rink-core` 0.9.0 is under
MPL-2.0 and brings seven crates, and `evalexpr` 14.0.0 knows no units.

- **A library, not the core** (D15, EX-3): roots, logarithms and unit
  tables proved anew would be a project of their own.
- **What it reads wrongly is settled first, in the core** (component
  164,
  [verification.md §164](verification.md#164-how-a-sum-is-spelled)): it
  drops a comma between any two digits, so that `1,5 + 1` is 16; it
  reads `in` only as "convert to", so that `5 in to cm` is an error; and
  it does not know `fl oz`. The core also says where the amount ends and
  the target starts.
- **It cannot hold the app up or take it down.** It nests one call for
  each bracket and may compute for minutes (`100000!`). So a sum has at
  most 256 bytes and is worked out off the main thread, on a thread of
  its own with a 16 MiB stack, and is given up after half a second.
- **Its errors are words**, which may repeat what was typed. Kyubi says
  its own in their place (D92), and a test holds the ones it tells apart
  to the version in the lockfile.

### D466. A pattern works in every command on people, `*` is everybody, and `--yes` answers for both (accepted)

The owner asked for this on 2026-12-26. It takes the place of what D461
and D470 say of patterns and `--yes`; the rest of both stands.

- **Where.** `/kick`, `/ban`, `/unban`, `/op`, `/deop` and `/delete`
  (D467) take patterns. `/invite` does not: there is no list of the
  people of a server who are not in the room.
- **Everybody.** A pattern that every user ID matches is taken, and `*`
  alone is one, as the first of the people named: `/delete * --all`.
  Behind somebody it is text as before, so that the reason of
  `/kick @carol:example.org * again *` does not name the whole room. For
  the acts on people a pattern still never means the account itself, nor
  those there is nothing to do to.
- **`--yes`** answers the question for a pattern, for a space behind
  `--in` and for many, as it does for one person. The list is drawn and
  the run goes on at once, so that it can be seen, paused and cancelled.
  What cannot be taken back (MO-7) is still asked, since the command did
  not say that it would happen.
- **Without `--yes`** the question lists everybody the pattern matched,
  as before.

Reason: whoever types `-y` behind a pattern has said both, and a
question all the same makes the flag useless in the case it is for. The
list and the cancel stay, and `--dry-run` shows the same list first.

### D467. `/delete` finds messages in the room's history and deletes them (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-26 for a command like the one Sable has
([its source](https://github.com/SableClient/Sable/blob/dev/src/app/hooks/commands/moderation.ts),
read 2026-12-26: users or servers, `-past`, `-t` and `-r`), with a
number of messages, with all of them, and with `*` for everybody.

- **How it is typed.** `/delete` (`/purge`), then people and patterns as
  for `/kick`, and how far back: `-p`, `--past` a span such as `30s`,
  `5m`, `2h`, `1d`, `1w` or `1d12h`; `-l`, `--last` a number; or `-a`,
  `--all`. One is needed, since nobody should delete a whole history by
  leaving a word out. `--past` and `--last` hold together, and `--all`
  stands alone. The other flags are those of `/kick`, and `-t`,
  `--type`.
- **Which messages** (`kyubi_core::sweep`, component 176). The room is
  read from its newest event back. A message counts when one of the
  people named sent it, the account's own included (`*` is everybody),
  it is not deleted yet, and by its own time it is in the span.
  `--last 20` is the 20 newest that count, in each room, whoever sent
  them. Reactions, votes and calls are no messages, and a room's
  settings are never touched. `--type`, any number of times, takes
  events of those types instead of messages, `m.reaction` for one.
- **Times are the senders' word.** A server can date a message as it
  likes. So one with a time before the span is left out and does not end
  the reading; only 200 events in a row before the span do. What was
  dated back is found with `--last`. The question shows the times.
- **Edits go too.** An edit is an event of its own and keeps its text
  when the message is deleted. An edit goes with its message, whatever
  time it bears, and with `--past` one of an older message goes alone,
  which brings back what the message said before. Messages go before
  their edits, so that an earlier wording never comes back on the way.
- **The question** shows whom the messages are by, with a number for
  each, from when to when, and how many are left out because the account
  may not delete them. The reading can be stopped there, and what was
  found by then is offered. The list is fixed when it is agreed to.
  `--dry-run` shows it and has nothing to agree to, and `--yes` skips
  the question.
- **No batch request.** The specification (v1.18) deletes one event at a
  time. The proposal to redact a user's events in one request
  ([MSC4194](https://github.com/matrix-org/matrix-spec-proposals/pull/4194))
  is not in it, and asking for it would name an unstable identifier
  (D23).

Reason: a wave of spam is many messages by a few people within minutes,
and the menu of one message at a time cannot keep up with it.

### D468. Many messages are deleted by one path (accepted)

`/delete`, and whatever else deletes several messages, hands a list to
one place in the interface (`workspace/deleting.rs`), which asks one
question and starts one background task (D680) with a step for each
message. `kyubi_matrix::account::deleting` alone sends the requests:
each message is judged by the core right before its own, by who sent it,
the room's power levels then and whether it is on the list that was
agreed to; a room the user keeps read-only is held back by the guard of
all sends (D350); each request goes once, waits as long as the
homeserver says, and can be paused and cancelled between two. A task
that a quit cuts off is not kept: the messages that are left can be
found again.

Reason: as D470 for people.

### D469. `/whois`, one's own name and picture in one room, and silly commands on request (accepted; the choices listed as proposed are proposed)

The owner asked for these on 2026-12-26.

- **`/whois`** takes one person, a mention or a whole user ID, and opens
  the profile view, as a click on their name does. What that view asks a
  homeserver is its own rule (D440). For now the person has to be in the
  room: the view also asks the profile's other accounts which rooms they
  share with that person, and a stranger's name should not reach their
  homeservers. When the view asks them only about people whom the
  panel's own account has met, the limit goes.
- **`/myroomnick <name>` and `/myroomavatar`** change the name and the
  picture the user is shown with in the room they are typed in. Both
  live in the account's own `m.room.member` event there, which everyone
  in the room reads, and the commands' help says so. `--clear` goes back
  to what the account has everywhere. No other room and not the
  account's profile is touched.
- **Only that field, and only as a member.** The same event is what
  joins a room. So it is read from the homeserver right before it is
  written, in one turn of the account, and `kyubi_core::own_member`
  (component 182) says whether it is written and which fields it keeps:
  never for an account that is invited, removed or banned, and all but
  the changed field as they were. Three fields are left out, since they
  belong to the join they came with and not to a change of name:
  `reason`, `third_party_invite` and `join_authorised_via_users_server`.
  A homeserver refuses a new event that repeats the last one without
  that server's signature
  ([room version 8](https://spec.matrix.org/v1.16/rooms/v8/#authorization-rules)).
- **A picture goes out clean.** It is chosen in the system's file
  dialog. Everybody can fetch it from the homeserver, without a key, so
  it is cleaned and made at most 1024 pixels wide or high as an
  attachment is by default, whatever `privacy.attachments.*` lets a file
  in a message keep (**proposed**), and what cannot be cleaned is
  refused without a question. That the room would take it is asked
  before the upload.
- **The silly commands** (`/shrug`, `/tableflip`, `/unflip`, `/lenny`)
  are offered only where `composer.silly_commands` is on, which it is
  not by default. Off, they stand in no list, and one that is typed is
  refused with the setting's name, not sent as text.

Reason: a name for one room is common in Matrix, and had no way in here;
a list of commands is shorter without those most people never want.

### D470. One checked path for moderation, in the core, one act or many (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-22 for an interface for the administrators
and moderators of rooms and spaces, server access lists included, and in
another request for slash commands with bulk actions. Until this record
kyubi could do none of it: it showed roles and could edit a space's
rooms.

- **One path.** What an account may do to a person in a room, or to the
  room itself, and which steps ask first, is `kyubi_core::moderation`
  ([verification.md §115](verification.md#115-moderation)). The members
  view, a message's menu, the Manage view (D471) and the slash commands
  hand their acts to `kyubi_matrix::account::moderation`, which asks the
  core and is the only place that sends one.
- **The acts on a person** are: invite them (which is also how a request
  to join is granted), remove them (which also takes back an invitation
  or turns a request down), ban, unban, and set their power level. What
  is allowed follows the authorization rules of the room's version
  ([room version 12](https://spec.matrix.org/v1.18/rooms/v12/), read
  2026-12-22): a person is removed, banned or unbanned only by someone
  whose power is above theirs and reaches the level the room asks for;
  unbanning asks for the levels of both a ban and a removal; nobody
  gives a power level above their own, or changes that of another person
  who has their own level or more; and a creator of a room whose version
  gives creators unlimited power is above every number and is never
  acted on.
- **Many at once.** An ask is a list of (room, person) pairs of one
  account, one act and one reason. The list is fixed when the question
  is shown: whoever joins afterwards is not added, and a pair that
  changed meanwhile is judged again and refused, never widened. The
  requests go out one after another, wait as long as the homeserver says
  when it wants a pause, and can be stopped. After a pause, and for each
  person just before the act, the membership is read from the homeserver
  and judged again; a change of role also reads the levels again.
  Several people are drawn as a list from the start, also with `--yes`,
  so that the run can be seen and stopped. A dry run nobody waits for
  any more is stopped. The end is a count of what was done, what was
  refused and why, and what is not known.
- **What asks first.** Removing and banning always ask (**proposed**),
  and there the reason is typed. So does any act on more than one pair,
  any list that came from a pattern or from "everywhere" rather than
  from names, and anything the account could not take back itself.
  Inviting, unbanning or changing the role of one person does not. A
  command's `--yes` stands for the answer, except for a pattern and for
  what cannot be taken back, which are always asked.
- **What cannot be taken back** is said in the question, in its own
  line: giving someone the account's own power level or more, since only
  someone above both can lower it again; lowering one's own, by name or
  by lowering what everyone has; and banning someone without the power
  to lift the ban. If this becomes true only after the user agreed,
  because the room changed meanwhile, it is asked again. What else might
  count is Q770.
- **An agreement covers what was shown**: this person in this room, this
  act and the membership they had, or these permissions, or these
  servers. Anything more is asked again, so an agreement to turn a
  request down does not remove someone who has joined since.
- **A dry run** gives the same answers and sends nothing.
- **A room the user keeps read-only** ([D350](#decision-records)) holds
  back every act and every edit there, and a dry run says so. The other
  rooms of the same ask go on. To the core of that guard a removal, a
  ban, a power level and a setting are one act, a change of the room's
  state (its `SpaceEdit`).
- **An invitation can go without the history.** Into an encrypted room
  whose members may read what was said before they came, the SDK shares
  the keys of the earlier messages first (MSC4268), and sends no
  invitation when that fails (Q70). The question then says so and offers
  to invite without the earlier messages (`moderate::WithoutHistory`,
  `w`). It is never done unasked.

Reason: these acts are done by one person to others, in the open, and
several cannot be undone. A rule kept in each screen and each command
would be kept differently in one of them.

### D471. The Manage view: what everyone in the room sees, edited in one place and saved together (accepted; the choices listed as proposed are proposed)

- **A view of its own**, `kyubi.panel.manage`, of (account, room), for
  rooms and spaces alike. `manage::Open` (`space o e`) opens it for the
  room in focus; a room's, a space's and a panel's menu have "Manage
  room" or "Manage space", and room info (D362) a button. Someone
  without the power to change anything can open it and read it: each
  control they cannot use says which role can.
- **Not kyubi's settings.** Kyubi's own settings of a room (D145, D146)
  are private to the user. What this view edits is the room's state,
  which everyone in it sees and is told of. The head of the view says so
  in one line, and links to the other. The two are never on one screen.
- **Four sections** (**proposed**): *Overview* (name, topic,
  encryption), *Access* (who can join, who can read earlier messages,
  whether the room is in the homeserver's public list), *Permissions*
  (which power level each thing takes) and *Servers* (the access list,
  D472). People are not a section: the members view does that (D473),
  and the head of this view has a button to it.
- **Edits wait for Save** (**proposed**). A change is marked where it
  was made, and a bar at the foot says how many there are, with "Save"
  and "Discard" (`secondary-s`, `shift-u`). Several permissions then
  make one event, not one each. Leaving the panel with unsaved changes
  keeps them until the panel closes.
- **An edit is a change, not a copy.** The actor reads the room's state
  from the homeserver just before it writes, and applies only what the
  user changed, so an edit another administrator made meanwhile is kept.
  A change is never dropped because a read failed.
- **Permissions in words.** Each is a sentence ("Remove people") with
  the role it takes: Everyone, Moderators, Admins, or a number. The
  numbers are there for whoever wants them and are not needed.
- **A join rule names whom it lets in.** The choice "members of a space"
  gives the names of the spaces, counts those the account does not know,
  and is saved with exactly those rooms; a rule that names rooms already
  keeps them.
- **What is warned of**: a permission that everyone in the room would
  get by the edit; opening the room to anyone; letting anyone read it
  without joining; and turning on encryption, which cannot be turned off
  again.
- **For a space**, *Servers* can apply its change to the rooms of the
  space the account may edit as well, each on top of that room's own
  list.

Reason: a newcomer looks for this screen. The owner named Sable's (AGPL)
as a reference; it was read for ideas on 2026-12-22 and nothing was
taken over. Staging is what Discord does and what lets a matrix of
permissions be one event.

### D472. A server access list that would shut out the account's own server is refused (accepted)

`m.room.server_acl` says which homeservers may take part in a room
([specification](https://spec.matrix.org/latest/client-server-api/)).
A list that leaves out the account's own homeserver takes effect on the
other servers at once: they drop everything the account sends after it,
the correction included.

- **Refused, not asked.** The core refuses an edit whose result does not
  let the account's own server in, which covers one that lets no server
  in. There is no answer that does it anyway: nobody means it, and
  nobody on that server could undo it.
- **What it does is shown before it is sent.** The view lists the
  servers of the room's members with how many are on each, and marks the
  ones the list as edited would shut out. An edit that newly shuts out a
  server with members in the room asks first, and names those servers,
  every one, and those with members in the other rooms of a space it
  goes to as well.
- **The matching is the core's**: `*` for any run of characters, `?` for
  exactly one, without regard to ASCII case, over the server's name
  without its port, and deny before allow, as the servers do it. A list
  that is absent lets everyone in; one that is present with nothing
  allowed lets nobody in.
- **An entry is checked before it is taken.** An entry with a port never
  matches anything, so it is refused with that reason. `evil.example`
  does not cover `matrix.evil.example`; the section says that
  `*.evil.example` is what does.
- **Shutting a server out does not remove its members.** They stay
  listed, and see and send nothing new. The question says so and offers
  nothing more; removing them is an act of its own.

### D473. Moderation in the members view, and requests to join (accepted; the choices listed as proposed are proposed)

- The members view and its sidebar get the acts on what is selected:
  `members::Remove` (`shift-x`), `Ban` (`shift-b`), `Unban` (`shift-u`),
  `SetRole` (`shift-r`) and `LetIn` (`a`, which also invites whoever
  left), each in the member's menu and in the palette, where the core
  lets the account do it. Somebody the room has never seen is invited
  with the dialog that was there before.
- `x` (`members::Mark`), or `secondary` and a click, marks people, and
  `secondary-a` marks everyone the list shows under its filter. An act
  then takes all of them, in one question that lists them. A bar over
  the list says how many are marked and has the acts as buttons. If
  everyone marked has left the list meanwhile, the next act is refused
  with that reason and does not fall back to the selected member.
- People who asked to join are a fifth list, *Asking to join*, where `a`
  lets the selected or marked ones in and `shift-x` turns them down.
- A message's menu has "Remove from room" and "Ban from room" for its
  sender, where the account may (**proposed**).
- In a space, the question of a removal or a ban has a box "Also in the
  rooms of this space", which adds the pairs of the rooms the account
  knows and may act in, and counts them (**proposed**).

### D480. A saved layout is sealed with its profile, and opens as it was saved (accepted as a feature; the choices listed as proposed are proposed)

`space w s` and `space w o` were designed as named files under
`<config>/layouts` ([D32](#decision-records),
[ui-and-keyboard.md](ui-and-keyboard.md#layout-presets-and-saved-layouts)),
with a dialog to warn that a layout with rooms names them in plain text.
On 2026-12-21 the owner decided that no room or account ID goes into the
files kyubi writes under `<config>` (D146), and on 2026-12-22 that
profiles are what keeps accounts apart (D134). A saved layout names
both, so it moves. This supersedes the part of D32 that names layouts
among the plain files.

- **Where.** A saved layout is kept in its profile's entry of
  `session/windows.enc`, sealed like the window's own layout, in the
  same form. A profile lists its own layouts and no other's, and nothing
  of them is in a file the user edits. A layout of which this build can
  read the name alone is listed, refused when opened, and written back
  as it was read. The user may still rename it, replace it, once asked,
  or delete it.
- **Two forms** (**proposed**). *With its rooms*, the default, keeps
  every panel, as the save at quit does (D110). *The arrangement only*
  keeps the splits, docks, sizes, links and the views that show no room,
  as the core's `shape_only` gives it; a centre group left empty starts
  with the start panel.
- **What a layout leaves out** (**proposed**). The zoom and the
  histories, as every save does; the window's size and place, since
  opening a layout should not move the window (D121); which spaces the
  navigator has folded and which account it browses (D118); and drafts,
  which are message content and their rooms'.
- **Opening** (**proposed**). A layout with its rooms opens as it was
  saved: the room being read is not carried into it, because a layout is
  a place to come back to, and the way back is one step. A panel whose
  account is not in the profile, or whose room the account has left,
  drops out as on a restore (D110). An arrangement, a preset among them,
  takes the room being read along, as before. A layout the core's loader
  does not take as written is refused, and the window stays as it is.
- **The previous layout** (**proposed**). Each layout opened, and each
  reset, keeps the one it replaced as `previous` until the profile is
  disconnected or kyubi quits, in memory alone, with the unsent drafts
  and the member lists its panels had. Opening it is an open like
  another, so doing it twice comes back.
- **Names** (**proposed**). At most 40 characters, with single spaces
  and none at the ends. Two layouts of a profile differ in more than the
  case of their letters (each taken to lower case, to upper case and to
  lower case again), and none has the name of a preset or `previous`.
  Saving under a name that is taken asks before it replaces that layout.
  A profile keeps at most 100. Which of these holds is the core's to say
  (D15), in `kyubi_core::saved_layouts`
  ([verification.md §116](verification.md#116-names-of-saved-layouts)).
- **An account that leaves the profile** takes its panels out of every
  saved layout of that profile and out of `previous` at once, by the
  rules a restore drops them by, and its drafts there go with them; a
  layout loses no other panel for it. One that moves to another profile
  leaves the saved layouts once it has moved, since a move that fails
  brings it back. Of a layout that names the account and that this build
  cannot load, only the name is kept, since what else names the account
  in it cannot be told.
- **Several accounts.** Opening a layout asks each account for its rooms
  at once. They are one profile's, whose accounts wait for each other
  only where the user turned the delays on (D134), and a start restores
  its rooms the same way.
- **Where it is reached** (D25, D200). `space w o` and
  `secondary-shift-o` list the layouts, and `space w s` saves one, as
  `secondary-s` does in the list: `secondary-shift-s`, which D50 meant
  for it, is the profile switcher's. A tab's right-click menu and the
  palette have both. The list has a button on each row to rename it, to
  save over it and to delete it, each with a key.

Reason: the owner's rule of D146, applied to the one other file that
would have held room IDs. Nothing is lost with the plain file that
anyone uses today, since nothing read it; a layout to share or to keep
beside one's configuration can be an export of an arrangement later.

### D500. One setting says how much a room notifies, and what is not set defers outward (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for granular control of notifications,
with another client's menu of a room as the example, and settled the
model the same day: one setting, which a room without a value takes from
the next scope outside it, and "Mentions and keywords" outermost.

- **The setting** is `notifications.level`, with the max scope `room`
  (D145). Its values are `all` (all messages), `mentions` (mentions and
  keywords), `quiet` (mentions and keywords, no unread dot) and `mute`.
  The default is `mentions`.
- **Unset defers outward** through the scopes every setting has: the
  room, its space and the spaces above that, the account, the profile,
  all profiles, the default. A room in several spaces takes the level of
  the one [the space chain](configuration.md#the-space-chain) finds, as
  it does for every setting. A room's and a space's level are sealed
  (D146). A policy that sets it decides for every room.
- **It is kyubi's own.** Nothing is sent when a level changes, and the
  push rules on the homeserver stay as they are, as with D340 and D66.
  So a level holds on this computer. The planned form, a room's level
  kept as a push rule, had one place for a room and none for a space, a
  profile or all profiles; it is dropped
  ([Q791](open-questions.md#for-the-user) asks whether other clients
  should follow a room's level all the same).
- **A rule another client set for one room counts** where kyubi has no
  level for that room (**proposed**): a room muted in another client
  stays muted here, until it is given a level here. The homeserver's
  defaults for all rooms do not count, since every account has them and
  they say "all messages".
- **Direct messages** have a default of their own (**proposed**,
  [Q790](open-questions.md#for-the-user)): `notifications.direct_level`,
  with the max scope `account`, is `all` by default and may be `same`,
  which makes them follow `notifications.level`. It applies to a direct
  room that has no level and no rule of its own.
- **What a level lets through.** The account's push rules are still
  asked about each message, without the rules that are for its room
  alone and with the default rules for ordinary messages turned on. What
  they leave out (notices, edits, a muted sender, everything while the
  master rule is off) stays out. Of the rest, `all` lets every message
  through; `mentions` and `quiet` those that a rule names for another
  reason than being a message: mentions, `@room`, keywords and rules the
  user made; `mute` none.
- **A message whose key is not here yet** says nothing of whom it
  mentions. At `mentions` and `quiet` it waits, and is asked about again
  once matrix-sdk has decrypted it, unless the user has read it
  elsewhere or it was deleted by then. At `all` it notifies at once as
  an encrypted one, as D432 has it for every room. At most 256 messages
  of an account wait, and none is asked for over the network.
- **An event is asked about once.** A sync brings some again, as when a
  room is opened; a level raised since then does not make them notify.
- **Threads.** A reply in a thread is left to `threads.notify`, which
  says which threads are followed, under every level but `mute`
  (**proposed**). Otherwise the default level would silence the threads
  the user follows.
- **The other switches stay.** `notifications.enabled`,
  `notifications.muted`, a timed mute (D340) and quiet hours (D341)
  silence what a level lets through. A mute, timed or not, stays silent
  for mentions too (the owner's answer to Q640): who wants mentions
  chooses `mentions` or `quiet`.
- **Where it is set** (D25, D200). `notifications::Levels` (`space q n`,
  the palette, "Notifications" in the menu of a room or a space) opens a
  dialog with the levels, the one in force marked and where it comes
  from said. `notifications::SetLevel` sets one directly. The settings
  editor has both settings, for each scope.

*Changed the same day by D504:* `notifications.muted` is gone. An
account at `mute` is silent for direct messages too, and for rooms that
another client set to notify.

Which level applies and what it lets through are `kyubi-core`'s
(`kyubi_core::levels`, component 117 of
[verification.md](verification.md)).

Reason: one rule that the user knows from every other setting, instead
of a second system of defaults; and the levels are read for each
message, so a room that joins a space tomorrow has the space's level
without anything being written for it.

### D501. A dot says that something is unread, a number counts mentions and keywords (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the marks of another client, on the
space rail and in the room list.

- **A room** shows a number while messages in it mention the user or
  hold a keyword, and the number counts those alone, at every level. It
  shows a dot while anything else is unread, but not at `quiet`. A room
  at `mute` shows neither, and has the crossed-out bell of a timed mute.
  D451's column, colours and sizes stay.
- **A space** on the rail and a folded subspace in the list show the sum
  over the rooms in them, through all their subspaces, each room counted
  once however many ways lead to it; and a dot where there is no number
  and one of the rooms shows a dot. The pinned tabs do the same over the
  rooms they list. Before, a space looked at the rooms directly in it
  and showed no number.
- **An invitation** keeps its dot: it waits for an answer whatever the
  level.
- **A timed mute** leaves the marks of the room as they are, as D340 has
  it.
- **The window title's** total counts the same mentions, those of rooms
  at `mute` left out. *Amended on 2026-12-23 by D830:* the title has the
  total of the taskbar's badge.
- **Before the account has reported its levels** a room is marked as at
  `mentions` (**proposed**).
- **What the count rests on.** The mentions are matrix-sdk's
  `num_unread_mentions`, by the push rules on the homeserver. In a room
  that another client muted there, it counts none, so a level set here
  brings back the notification and the dot but not the number.

### D502. "Does this notify?" answers by the level (accepted)

`notifications::Why` (D342) named the rule on the homeserver as the
reason. It names the level instead where that decides, and says where it
comes from: the room, a rule another client set, the default for direct
messages, or the setting outside the room. The answer offers the dialog
of D500.

### D503. A notification may show the text of encrypted messages and the room's name, by two settings (accepted; the choices listed as proposed are proposed)

The two settings that the owner chose on 2026-12-12 (Q136,
[D78](architecture.md#decision-records)) are built, after the owner
asked on 2026-12-23 for a choice about encrypted messages beside
`notifications.content`.

- **`notifications.show_encrypted_text`** (max scope `room`, on by
  default) says whether a notification at `full` shows the text of
  encrypted messages. It has no effect at `generic`, the default, or at
  `sender`, since neither shows any text.
- **`notifications.show_room`** (max scope `room`, off by default) says
  whether a notification names its room, at every content level.
- **What the operating system learns.** What a notification shows is
  handed to the operating system in the clear. It can keep it in a
  history and pass it on to a phone or a cloud service. The descriptions
  of both settings and of `full` say so, and that `full` includes
  encrypted messages. The safe value of both is off, which stands in for
  one that cannot be read.
- **An encrypted message is one that came encrypted** or that is in a
  room not known to be unencrypted (**proposed**, answers
  [Q385](open-questions.md#for-the-user) (a)). A homeserver that leaves
  out a room's encryption state cannot make kyubi hand over text that
  the setting holds back.
- **The room's name is `m.room.name` alone** (**proposed**, answers
  [Q265](open-questions.md#for-the-user) (7)). For a room without one,
  matrix-sdk computes a name from its members. A `generic` notification
  of a direct message would then name the sender, which `generic` leaves
  out. So a direct room without a name is not named.
- **What was shown stays.** Turning a setting off changes later
  notifications. Those the operating system holds already stay until
  Kyubi quits or notifications are turned off (D62).

Reason: the settings were chosen and proved in the core and read by
nothing, so `full` said nothing about encrypted messages and could not
be narrowed for them.

### D504. An account is muted by its level (accepted; supersedes D66; the choices listed as proposed are proposed)

The owner agreed on 2026-12-23. With D500 an account could be silenced
in two ways, `notifications.muted` and the level `mute`, beside
`notifications.enabled`. `notifications.muted` is gone, and muting an
account means setting `notifications.level` to `mute` for it.

- **It silences the whole account.** While the level of the account as a
  whole is `mute`, whether set for the account, its profile or all
  profiles, direct messages are silent too, and so are rooms that
  another client set to notify.
- **What still notifies.** A room that has a louder level of its own in
  kyubi keeps it, and so do the rooms of a space that has one, but for
  direct rooms (**proposed**). No room becomes louder: one that another
  client muted stays muted. `notifications.muted` silenced those as
  well; that is the price, and it lets the user mute an account but for
  one room.
- **The window's title** leaves a muted account's mentions out, as D66
  had it, but counts those of a room with a louder level of its own.
  Until the account has reported its levels, a moment after the start,
  its rooms count as at `mentions` (D501).
  *Amended on 2026-12-23 by D830:* the title has the total of the
  taskbar's badge, which goes by each room's level.
- **A timed mute** (D340) still silences everything in the account, for
  as long as it holds. "Mute this account" offers its lengths and leads
  to the account's level for a lasting mute (**proposed**).
- **`notifications.enabled` stays** as the switch over all levels, which
  "Do not disturb" uses.
- **No migration.** A `notifications.muted` left in a settings file is a
  key kyubi does not know: the file is read, the key is kept and named
  in the diagnostics, and it has no effect (D147).

Reason: one setting fewer for the same thing, and the level says more:
it can be set for a profile or for one room, and leaves exceptions.

### D505. A tab shows what is unread in its room (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the unread dot and the number on tabs
as well.

- **A room's tab** shows the mark of its row in the room list, the same
  number or dot by the same level (D501), after its name. The shown tab
  has it too: what is unread there stays unread until it is read.
- **A thread's tab** shows what is unread in the thread and not in its
  room (**proposed**): a number for mentions, a dot where the thread
  counts for the user (TH-1), and nothing in a room at `mute`.
- **What else is open about a room**, such as its members, its settings
  or a search, shows neither (**proposed**): nothing is read there, and
  the room's own tab says it.
- **A collapsed group** names one of its tabs at most, so its strip
  shows the marks of all of them together, each room and thread once
  (**proposed**).
- **A room without a tab**, alone in its group, has its row in the room
  list and no second mark in its header.
- A tab's accessible label ends with the words the row has ("2
  mentions", "unread"), and the automation's snapshot gives each panel
  `unread` and `mentions` (protocol 64). The dot takes the room's colour
  by the switch of the row's, `room_list_unread`.

Which marks they are is `kyubi-core`'s (`level_marks`, `total_marks`,
`thread_badge`).

Reason: who keeps several rooms open looks at the tabs, and had to find
each room in the list to see that something was written there.

### D510. Custom emoji and stickers are drawn as pictures, under the rules of every other picture (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for stickers and custom emoji, reactions
included. Until then a sticker was a line of text, a custom emoji in a
message was `[image: name]`, and a custom reaction was its raw `mxc://`
address.

- **What counts.** A sticker is an `m.sticker` event. A custom emoji in
  a message is an `img` of the formatted body that has the attribute
  `data-mx-emoticon`, whatever its value, and an `mxc://` source
  ([Matrix 1.20, image packs](https://spec.matrix.org/v1.20/client-server-api/#image-packs),
  read 2026-12-23). A custom reaction is an `m.annotation` whose key is
  a valid `mxc://` address
  ([MSC4027](https://github.com/matrix-org/matrix-spec-proposals/pull/4027),
  open on 2026-12-23, and what Cinny and Sable send). An `img` without
  the attribute stays `[image: name]`.
- **The same gate, cache and route as a picture in a message** (D190).
  The core's `media_loads` answers for each, by the room it is shown in,
  so `privacy.media.autoload`, `privacy.media.autoload_other_servers`
  and the homeserver's preview policy hold for them too. Nothing is
  fetched that was not drawn, and only through the account that shows
  it. A custom emoji is made from the homeserver's 320 × 240 thumbnail
  and a sticker from the 800 × 600 one, so both stand still
  (**proposed**; moving ones are in `TODO.md`).
- **Named wherever it is not seen.** A custom emoji is `:name:` in a
  copy, a label, a snapshot, a quote and the message list's preview, and
  in the message itself while its picture is held back or failed. Its
  name is the `title` of the `img`, or else its `alt`, without colons at
  the ends. A sticker is called by its description. A reaction carries
  no name the SDK gives out, so kyubi takes the one the first pack of
  D511's order gives the same picture, and else says "custom emoji".
  kyubi never shows, speaks or puts in a snapshot the address of a
  picture.
- **Size** (**proposed**). A custom emoji is as high as the line it
  stands in, and takes a square place there however wide it is, so that
  a picture coming in moves no text. A sticker is at most 160 design
  pixels a side.

Reason: a picture in a line of text is a picture fetched from a server a
stranger chose. The rules the user set for pictures would mean little if
a one-line message could go round them.

### D511. Which image packs an account has, and in what order (accepted; the choices listed as proposed are proposed)

- **Where they come from.** In this order, each pack once, at its first
  place: the account's own pack, the packs it enabled for every room,
  those of the room the panel shows, and those of the spaces the room is
  in. The last three are the specification's order, which matrix-sdk
  0.20.1's `matrix_sdk_ui::image_packs` answers with. A thread takes its
  room's.
- **The older names are read too.** Image packs reached the
  specification with Matrix 1.19. On 2026-12-23 Cinny and Sable still
  wrote the names of the proposal's older form: `im.ponies.room_emotes`
  in rooms, and `im.ponies.emote_rooms` and `im.ponies.user_emotes` in
  account data. Without them most packs in use would be missing, so
  kyubi reads both. Where one pack is there under both names, its images
  are the specification's; a pack without images counts for nothing
  under either. One enabled for every room under either name is enabled,
  whichever name its images are under. kyubi writes neither.
- **One small request of its own** (**proposed**). The SDK's room list
  asks for the specification's packs and cannot be told to ask for the
  older ones, so kyubi asks for those itself, with one sliding sync
  request for the room, its spaces and the rooms with a pack enabled for
  every room, which asks for that one event type and no messages. It
  goes out when a picker opens, the `:` menu first opens, or a custom
  reaction is first drawn in a room, and again only after ten minutes.
  One that only a drawn reaction causes waits a random moment of up to a
  second, so that two accounts that show one room do not ask together.
  An account that is not connected does not ask, and asks once it is.
  Where the request fails, the specification's packs are listed alone.
- **What a pack is for.** An image is an emoji, a sticker or both: as
  the image says (the older form), or else as its pack says, and both
  where neither does.

Reason: packs belong to rooms, and which one a name means must not
depend on what arrived first. The order is the core's
([verification.md §118](verification.md#118-image-packs)).

### D512. Sending custom emoji and stickers (accepted; the choices listed as proposed are proposed)

- **One picker** (**proposed**). `secondary-e` opens the emoji picker,
  which lists the packs' emoji by pack behind the recent ones, and
  `secondary-e` again, or a click on "Stickers", turns it to the
  stickers. A sticker is sent as soon as it is taken, as an answer to
  the reply target if there is one, and leaves the draft alone. The
  picker for a reaction has emoji only. The `:` menu offers a pack's
  emoji beside Unicode's, with the pack's name.
- **In the draft** a custom emoji is one unit like a mention (D410), and
  belongs to the account whose pack it is from: it is never sent through
  another. A message to several rooms and a forwarded one take it as
  `:name:`, since those can leave through other accounts and to rooms
  that never saw the pack (**proposed**).
- **What goes out.** In a message, the `img` the specification gives,
  with the picture's address, its name and a height of 32, and `:name:`
  in the plain body. A sticker has the picture's address, its
  description and the size the pack states; a file name or anything else
  a pack's `info` holds is left out. A reaction is the address alone.
  All go through the checks of any message: read-only rooms (D350), the
  send-as question and the draft's rules.
- **What it gives away.** The address of a picture says which pack it is
  from to who knows that pack, so an emoji from one room used in another
  can show there that the account is in the first. The picker names the
  pack it is from. The picture itself is never encrypted, also in an
  encrypted room, where the homeserver can tell from the fetches which
  one was shown; the picker says so there, as the specification asks.
- **Not built.** Making and editing packs, enabling one for every room,
  and the name a reaction could carry (MSC4027's `shortcode`):
  matrix-sdk 0.20.1 can send it with a reaction, but its timeline does
  not give the one a reaction came with. They are in `TODO.md`.

Reason: Discord and Cinny users expect both in the emoji picker. One key
that turns the picker over is one key to learn, and needs no further
button in a composer that has little room.

### D513. Reactions that mean one emoji are one reaction (accepted; the choices listed as proposed are proposed)

The owner asked for it on 2026-12-23, after another client showed a
reaction with an emoji and one with its short code beside each other,
drawn alike. The specification compares keys as they are, so such a pair
is two reactions to a server and to the SDK. This adds to D267.

- **What is one.** Keys that mean the same emoji of Unicode: the emoji,
  with and without `U+FE0F`, and each short code Kyubi knows for it
  between colons (`:tada:`), when that is the whole key. The codes are
  those the emoji picker finds emoji by (D411). Skin tones stay apart,
  since they are different emoji. A short code nobody knows stays a text
  of its own, also where a pack has a picture of that name: one name can
  be two pictures. A picture's address (D510) is one with itself alone.
- **How it is shown.** As the emoji, at the place of the first of its
  keys. Whoever sent it under two keys is one person and counts once.
  The people stand by key and then as they came, so D267's order holds
  within a key and not across two (**proposed**).
- **A press** where the account has not reacted sends the emoji, as the
  picker would, whatever the others sent. Where it has, the press takes
  back each of the account's reactions with that meaning, so that none
  is left which Kyubi says is gone. Each is a request of its own; where
  one fails, the reaction is still shown as the account's, and the
  status line says that it failed. The quick reactions, the digits, the
  picker and the media viewer all follow from this one rule.
- **Only what is shown changes.** The events stay as they were sent, and
  the message's source shows them.

The core decides which keys stand together, who is counted and what a
press does (`kyubi_core::reactions`, component 132); the shell looks up
what a key means.

Reason: the owner's request. Sending the emoji and never a short code
keeps the reaction one that every client draws.

### D514. Pointing at an emoji shows it large, with its name and its code (accepted; the choices listed as proposed are proposed)

The owner asked for it on 2026-12-23, for Unicode's emoji and custom
ones alike.

- **In a message**, the pointer over an emoji shows a tooltip with it at
  44 design pixels, as D267 draws a reaction, its name, and its short
  codes between colons. A custom emoji has the one name its sender gave
  it, and the tooltip says "Custom emoji" below it. An emoji without a
  short code shows its name alone. A link or a mention that holds the
  emoji keeps its own tooltip, and a masked spoiler shows none.
- **On a reaction**, the name and the codes stand above the people.
- **In the emoji picker** the line at the bottom shows the same of the
  emoji under the pointer or chosen by key, with its emoji as large. A
  tooltip there would cover the emoji beside it (**proposed**).
- **By key.** `timeline::ShowEmoji` (`g e`, "Emoji in this message" in
  the message's menu, and the palette) lists the emoji of the selected
  message in a card under the rows, each once, large and with its name
  and codes. It is D267's card with other contents: it follows the
  selection, `pagedown` and `pageup` scroll it, and `escape` or the same
  command closes it. That card names and spells each reaction's emoji
  too (**proposed**).
- **Nothing is asked and nothing is sent.** A picture is the one already
  loaded for the message. One that is held back has no large form, and
  its name says what it is.

Reason: the owner's request. A small emoji is hard to tell apart and its
name says what the sender meant; the code is what to type for it.

### D515. The quick reactions are a list of the user's own, and the ones they use most stand behind it (accepted; the choices listed as proposed are proposed)

The quick reactions were three emoji in the source: thumbs up, a heart
and thumbs down, on `l`, `h` and `d` and under an image in the media
viewer. The owner asked on 2026-12-25 to choose them, to be offered what
they use most, or both.

- **Two settings.** `timeline.quick_reactions` is the list, by default
  the three there were. `timeline.most_used_reactions` is how many of
  the most used stand behind it, from 0 to 6, by default 3
  (**proposed**). Both can be set for all profiles, a profile, an
  account, a space or a room.
- **The keys follow the list alone.** `timeline::QuickReact` sends the
  `nth` of it, and the `kyubi` preset has the first three on `l`, `h`
  and `d`. A key whose reaction changed by itself as habits do would
  send the wrong one, so what is used most gets buttons and no key.
- **An entry** is an emoji, or the name of one, with or without colons:
  `:tada:`. A name that is no emoji of Unicode's is looked up among the
  custom emoji of the room, by the first pack that has it. An address of
  a picture is not taken: it names a homeserver, and a settings file is
  plain text.
- **Places stay.** An entry that is no emoji, or a custom one the room
  does not have, shows no button, and its key says so. Those behind it
  keep their keys. The first eight entries count. An entry that means
  the same as one before it is shown once.
- **Where they are offered.** Under an image in the media viewer, those
  the message does not have yet, since the others stand beside them as
  its reactions. At the top of a message's menu, all of them, the ones
  the account has sent marked, since a press takes those back (D513).
  The menu opens on its first entry as before, so that `enter` never
  sends a reaction nobody pointed at; `up` from there goes to the emoji.
  They stand in one line, and the menu is as wide as that line needs.
  The buttons over a message are no part of this.
- **In the picker** the account's most used emoji stand behind what was
  picked in this window, before the common ones.
- **What is used most** is counted as D516 says.

Reason: a fixed list is learnt by the fingers and a changing one is
right without being set up. Each is wrong in the other's place.

### D516. How often each reaction was sent is counted per account and kept sealed (accepted; the choices listed as proposed are proposed)

D411 kept recently picked emoji in memory only, since a file of them
would need a reason. Offering the most used ones is that reason.

- **What counts.** Each reaction the account sends from this computer,
  however it was chosen. Taking one back counts nothing, and neither
  does what is sent elsewhere. Only an emoji of Unicode's or a custom
  one is counted, never another text.
- **Per account.** Accounts never share counts, also in one profile: a
  reaction offered in one account because another one uses it could tell
  others that both are one person.
- **Habits change.** The counts are halved when one reaches 64, so that
  what was used long ago gives way (**proposed**). Of two used equally
  often, the one used last stands first. 64 reactions are kept
  (**proposed**).
- **Where.** One value in the account's own store, sealed under its
  store key for this purpose alone, as its drafts are (D412). It holds
  no room, message, person or time. It goes with the account's data.
- **A settings file that cannot be read** has said nothing: the next
  broader value holds until it can, as for any setting without a safest
  value (D147). Counts made meanwhile go once the 0 is read again.
- **Off means gone.** Where `timeline.most_used_reactions` is 0 for a
  room, what is sent there is not counted. Where it is 0 for the account
  as a whole, the stored counts are deleted and nothing is counted in
  any of its rooms, also in one with a value of its own.
- **Nothing is sent.** Neither the settings nor the counts leave the
  computer. A name in the list that needs a room's packs asks the
  homeserver for them once the room is opened, as a message with a
  custom emoji does (D511): the user set it. A most used custom emoji is
  only looked up in what the account holds, since nobody chose to ask.
  The picture of either is fetched when a message's menu or the media
  viewer first draws it.

Reason: which emoji a person sends says something about them, so it is
kept as their drafts are, only as much as the ranking needs, and not at
all where they turn it off.

### D520. A room opens at the first unread message (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that rooms open at the unread mark. Until
this record a timeline opened at its newest message and sent its read
receipt with the first frame, so a room with a hundred unread messages
counted as read before one of them was seen, and `g u` led back to where
they began.

- **What is new** is a message of somebody else after the event the
  account's own read receipt stands on: a message, one that cannot be
  decrypted, or what a module or the fallback draws. A change of
  membership, name or topic is not, and neither is what the account
  itself sent, from any device. A room with nothing new, or one the
  account has no receipt in, opens at its newest message as before. A
  receipt on an event that no row draws counts as standing on the
  nearest row before it.
- **Where the view stands.** The first new message is at the top of the
  view, under a line that says "New messages". Where all that is new
  fits, the view ends at the newest message, which is then on screen.
  Nothing is selected, and the focus is where the opening put it (D205).
- **The line is Kyubi's own.** It is drawn from where the receipt stood
  when the room was opened, is kept in memory only and stays until the
  room is closed, or until its panel gets the focus again after the
  receipt has moved, from here or from another device, with something
  new after it. A room without a line gets one at the next focus where
  something new is after the receipt by then, such as what came while
  another window was in front. What arrives while the panel has the
  focus gets no line; the number on the Newest button (D521) counts it.
  `m.fully_read` is neither read nor written. This answers
  [Q470](open-questions.md#for-the-user) as it recommended.
- **A mark that is not loaded is looked for.** Kyubi asks for older
  messages, one page after another, as scrolling up does, for at most
  ten pages (**proposed**; 200 events). Meanwhile the newest messages
  are shown. When the mark is found the view goes there, unless the user
  has scrolled, selected, sent something or gone to a message since.
  When it is not, the room stays at its newest message, and a button at
  the top of the messages leads to the first new one: in the timeline
  where it is loaded by then, and otherwise in an event panel (D68). A
  receipt that has moved to another event that is not loaded is looked
  for again, but not while the event it stood on before is still loaded:
  receipts only move forward, so the new one has not arrived yet, and
  nothing changes until it has.
- **When the mark leaves the loaded messages,** because a sync left a
  gap and the timeline starts over, all that is loaded counts as after
  it. Too much counted as new costs a glance; too little would mark
  messages read that nobody saw.
- **The receipt waits.** While a room is still finding its mark, its
  panel does not count as showing its newest message, so no receipt goes
  out (SA-2). After that the rule is the old one: the receipt goes out
  when the newest message is on screen in the focused panel of an active
  window. Reading half of what is new and leaving sends nothing. Who
  ends the search by hand has chosen the room's end, so the receipt goes
  out from there as it did before this record, and the button to the
  first new message stays.
- **Any receipt of the account counts,** public or private, for the main
  timeline or for all threads at once, whichever client sent it. Of two
  the one on the later message does, and of two on messages that are not
  loaded the one sent later. A message of the account's own is no
  receipt, though matrix-sdk-ui counts it as one: who answers the tenth
  of a hundred messages has not read the other ninety.
- **A room waits for what the first sync answers say of it.** A window
  that comes back with a room open knows the room as it was when the
  application was closed: nothing would be new in it, and what came in
  the night would be followed as if it had just arrived. So where the
  receipt stands is not asked before an answer that speaks of the room
  is in its timeline, or one has come that would have. The very first
  need not, since it is about the top of the room list alone. That takes
  at most ten seconds (**proposed**), and meanwhile no receipt goes out.
  A computer that wakes with Kyubi running has no such wait yet
  ([TODO.md](../TODO.md)).
- **What counts as opening.** A timeline panel that was not there
  before: a room opened by click, key, palette or link, peeked at from
  the navigator (D99), or brought back by a restored window, a saved
  layout or `ReopenClosed`; and a tab that comes to the front and stood
  at its newest message when it was left (**proposed**). A tab that
  stood elsewhere keeps its place. A panel that was on screen all along,
  such as a split beside the focused one, does not move: it gets the
  line and the button.
- **A room opened for a message goes to that message,** as from a link,
  a search or the inbox, and not to the mark. It sends no receipt before
  it is there. Where the message turns out not to be in the timeline, or
  was deleted, the room opens as any other.
- **Nothing new is asked of the homeserver** but the pages, which are
  the request that scrolling up makes, through the account's own client.
- **The core decides** (`kyubi_core::reading`,
  [verification.md §119](verification.md#119-reading-a-room)).

Reason: what one wants from a room with unread messages is the first of
them, and a receipt should say what was read. Other clients (Discord,
Element, Sable) do the same or offer it.

### D521. Buttons over the messages lead to the newest, to the next mention and back (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for floating buttons to the newest message
and to the next mention, and for the "back" they had met in Sable. There
(read 2026-12-23 at `ae4487b`, `timeline-return-stack.svelte.ts`) a
click on the quote over a reply goes to the message it answers, and a
button then leads back to the reply.

- **Where they are.** Side by side over the lower edge of a timeline's
  messages, in the middle, where the button of [D265](#decision-records)
  stood: Back, the next mention, the newest message. This extends D265,
  whose button the last of them is. Each is there only while it leads
  somewhere, and none takes the keyboard's focus from the composer.
- **Newest** shows while the newest message is below the view, with the
  number of new messages down there that are newer than every new one
  that has been on screen. It goes there and follows new messages again.
  A line about a membership or a topic after the newest message does not
  count as one.
- **Next mention** shows while a message after the unread mark that
  mentions the user (what the push rules highlight, so keywords too) has
  not been on screen since the room was opened, with their number. It
  goes to the first of these below the view, or else to the first of
  all, and selects it. Being on screen is what counts, however it came
  there, but going to the newest message does not skip those between.
- **Back** shows after a jump up to a message from another: from a reply
  to what it answers, to a thread's root, to a pinned message, over a
  link to a message of the same room, or to the first unread one. It
  leads to the message the jump was made from, or, for a jump made from
  none, to the lowest one that was on screen. Jumps made one after
  another are gone back one at a time, up to 32 (**proposed**). A place
  that is on screen or above the view by then is passed over, and
  reaching the newest message forgets them all, as in Sable.
- **One back.** `workspace::JumpBack` (`alt-left`, `cmd-[` on macOS, the
  mouse's back button; D205, D494) first goes back within the focused
  timeline where Back would show, and only then to the panel before
  (**proposed**). `JumpForward` stays among panels.
- **A reply leads to what it answers** (`timeline::GoToReplied`, `g o`,
  and a click on the quote): in the timeline where it is loaded,
  otherwise in an event panel (D68).
- **The message gone to is pointed out.** It is drawn as the selected
  one though the composer has the keys, until another is selected or a
  message is sent. Nothing would say which it is otherwise.
- **Keys** (D25, D200). `timeline::SelectNewestRow` is on `alt-end`, and
  `timeline::GoToNextMention` on `alt-a` (with `ctrl` as well on macOS,
  as D119's chords), both in the composer too. Among the messages
  `shift-g` and `end` lead to the newest one, as before, and `g @` to
  the next mention.
- **Sending keeps the place while something new is below**
  (**proposed**). Otherwise a message sent from further up goes to the
  newest one, where it appears. Going there past unread messages would
  mark them read, which cannot be taken back.
- **"First unread message", in words, with "Mark as read" beside it.**
  Added on 2026-12-25, when the owner asked for Sable's "jump to unread"
  (read at `01df5ca` of Sable-next, `TimelineList.svelte`): a bar at the
  top of a room whose unread line is not on screen, with both. Kyubi's
  button at the top of the messages (D520) was an icon alone. "Mark as
  read" is `timeline::MarkRead` (`g shift-u`): it reads the room as
  [D431](#decision-records) does from the inbox, threads too, and leaves
  the view where it is. It shows only while the newest message is below
  the view, since the room is read there anyway. Both buttons go once
  the receipts are out, and stay where that failed. A second press
  meanwhile is refused. Sable's bar comes back after the unread line has
  scrolled away, and names a number. Kyubi's does neither
  (**proposed**): who was at the line has seen where it is, `g u` still
  leads there, and Newest has the number of what is left.
- **Threads and event panels** have none of these yet (TODO.md).
- **The core decides** which show, their numbers and where they lead
  (`kyubi_core::reading`,
  [verification.md §119](verification.md#119-reading-a-room)).

Reason: a room that opens in the middle of its messages needs a short
way to their end, and a jump that cannot be undone is one people learn
not to make.

### D522. An account can send no read receipts at all (accepted as a feature; the choices listed as proposed are proposed)

The owner was asked on 2026-12-23 whether Kyubi should be able to send
no read receipts, and said yes. A private receipt is not seen by the
people in the room, but the homeserver gets it: it learns which rooms
are read, when, and how far.

- **One setting, three values.** `privacy.receipts.send` is `none`,
  `private` or `public`, from the safest to the least safe, and takes
  the place of `privacy.receipts.public`. It holds where that one did,
  for a room, a space, an account or all, and `private` stays the
  default. The old key is not read any more: a file that has it is
  reported as one with an unknown setting is (**proposed**, since nobody
  has written it but the owner).
- **`none` covers every receipt**: those that follow what is on screen,
  a thread's, and those of the inbox's "mark read". The flag that marks
  a room unread (`m.marked_unread`), which matrix-sdk takes back
  together with a receipt, is left alone too, since taking it back says
  the same. `m.fully_read` is written in no case.
- **Threads that send none stay untold.** Where a room sends receipts
  and its threads send none, marking the room read names only what is
  outside threads (D431).
- **What cannot be read counts as `none`**, as the safest value does for
  every setting (D147). That changes SA-9, under which an unread setting
  gave the private receipt.
- **A read-only room** (D350) turns a public receipt into a private one
  and leaves `none` as it is.
- **Read all the same.** What would have been sent is kept on this
  computer instead, so the room and its line "New messages" (D520), its
  counts, its threads and the inbox go by it, now and after a restart.
  It is kept in the account's encrypted matrix-sdk store, beside the
  receipts that came from the server and under a type of its own, so no
  new file is written and a receipt from another client does not
  overwrite it. Of the two, the later one counts.
- **What it costs.** Other clients of the account, and the server's
  counts that a phone's notifications go by, keep showing the messages
  as unread. A log-out loses the marks with the store. When the setting
  goes back to `private`, the next receipt says how far everything was
  read, the time without receipts included.
- **What it does not hide.** The server still sees when a room's older
  messages or its pictures are fetched, and that somebody writes. Those
  have settings of their own, or none.

*Built (2026-12-23):* `kyubi_core::send::receipt_goes` decides where a
receipt goes, `kyubi-matrix`'s `account/own_reads.rs` keeps what goes
nowhere, and `kyubi_core::kept_read` says what is unread after it. What
was read this way does not notify either when its key comes late (D500).
Tried in the running app: a room read under `none` stayed read after a
restart, and the homeserver still had the earlier receipt.

### D530. A condition block may ask for the operating system (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for one configuration that works on every
computer, whatever its system.
[Condition blocks](configuration.md#condition-blocks) gain three
conditions, `[os=linux]`, `[os=macos]` and `[os=windows]`.

- **What holds.** Exactly the one that names the system kyubi runs on,
  in every lookup, with a room or without one. FreeBSD counts as Linux,
  as GPUI has it. Two of them in one block never hold together, and the
  file's diagnostics say so.
- **What such a block may set.** A block that asks for the system alone
  may set whatever the plain values around it may set, an
  application-only setting such as `privacy.attachments.ffmpeg_path`
  included, since no member of a room can make the condition hold. As
  soon as a block also has a condition of a room or a panel, the old
  rule stands and it holds only settings a room may set.
- **Trust.** The condition is trusted. A block with an untrusted
  condition beside it stays untrusted.
- **Precedence** (**proposed**). As every block: over the plain values
  of its own section and under the next scope, with ties broken by name.
- **The editor writes where the value is** (**proposed**). Where a
  file's own block for this system sets a setting, an edit or a reset of
  that setting in that file goes to the block, since a plain value
  beneath it would change nothing here. The other systems' values stay.
- **Policy files** still hold plain values only.

Reason: a file that a user keeps in a repository and shares between
computers otherwise needs a copy for each system, only because a
program's path or the zoom that suits its screens differs there.

### D531. Your own keys are a list in one keymap file, and it is the same file on every system (accepted as a feature; the choices listed as proposed are proposed)

The user keymap was designed as sections of a key context with a table
of keys ([ui-and-keyboard.md](ui-and-keyboard.md#user-keymap-files)),
and as a list of rules in
[the keybindings plan](plans/keybindings-and-actions.md). On 2026-12-23
the owner asked for it with the operating system in `when`. The list is
built; the sections are dropped.

- **One file,** `<config>/keymap.jsonc`, `.yaml` or `.toml`, for every
  profile and account. An entry of its `bindings` has `keys` (one or a
  list), `action` (a name, or `false` to take the keys away), and may
  have `args` and `when`. Accounts, rooms and profiles have no keys of
  their own ([Q366](open-questions.md#for-the-user), D840).
- **`when` may ask for the system,** as `os=macos`, anywhere beside
  other conditions, with `!`, `&&`, `||` and parentheses. The answer is
  put in when the file is read, so it is the same at every depth of the
  focus; GPUI would find it only on an element that carries it. `=` and
  `==` mean the same. A side of `>` that on some system holds by the
  system alone is refused on all of them, since it is no place to be
  inside of.
- **`secondary-`** is Command on macOS and Ctrl elsewhere, as in the
  built-in presets, so most entries need no condition.
- **Every entry is checked on every system,** also one for another
  system, so a mistake in it is seen where the file is written. An entry
  with a mistake is left out and the rest applies.
- **Order.** The file's entries come after the preset's and the
  modules', in file order, so at one depth the later one wins.
- **When it is read** (**proposed**). At the start, when it is saved
  ([D533](#decision-records)) and by `keymap::Reload`. A file that stops
  parsing leaves the keys of its last good read. `keymap::OpenFile`
  makes the file if there is none and opens it in the user's editor.

Reason: with a list, two keys for one action and one key with two
conditions are each one entry, and `when` is the word VS Code's users
know. The conditions of settings and of keys use the same names for the
systems, so one word is learned once.

### D532. New files are TOML, and Kyubi opens them in the user's own editor (accepted as a feature; the choices listed as proposed are proposed)

The owner said on 2026-12-23 that TOML was meant to be the default, that
the schemas the files name were missing, and that the settings view
should have a button that opens the file.

- **TOML** is the format of every settings and keymap file kyubi makes,
  and of `kyubi config defaults`. A file that exists stays as it is.
- **`kyubi config convert`** writes a file in another format with its
  comments, and never leaves two that count for one scope
  ([configuration.md](configuration.md#another-format)). The old file is
  kept beside it as `.bak` (**proposed**).
- **The schemas are written at every start** where they differ, and a
  start goes on without them.
- **"Edit as text"** opens the file of all profiles or of a profile in
  the program the system opens it with, else in the plain text editor,
  else shows its folder
  ([configuration.md](configuration.md#opening-the-files)). An account's
  settings, a room's and a space's have none, since they say whom the
  user talks to.

Reason: TOML has comments, no commas to forget and one way to write a
section. A text editor completes the keys and marks a mistake only where
the schema is there.

### D533. Saved files are in force at once, and a mistake keeps what was (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 whether kyubi reloads an edited
configuration while it runs. It did not. It does now, for the settings
files and the keymap file
([configuration.md](configuration.md#watching-files)).

- **A mistake loosens nothing and breaks nothing** (**proposed**). As
  D147 says for a file that stops parsing, what was in force stays. That
  now holds for each way a whole file cannot be read, a second file for
  one scope among them, and for a scope that had no file. A single value
  that cannot be read is the safest one where D147 names one, so
  `network.require_tor = "yes"` requires Tor and disconnects what is not
  on it. A setting without a safety order keeps the value it had.
- **A deleted file is believed at the second look** (**proposed**), one
  second later, since many editors replace the file they save.
- **The accounts' settings are not looked at.** They are sealed (D620).
- **It is said** (**proposed**): in which file, line and setting a
  mistake is, without a word of the file, or that the settings were read
  again and which of the changed ones wait for a start.
- **Each file stands alone** (**proposed**). One that cannot be opened,
  and a directory that cannot be watched, hold up none of the others: a
  `network.require_tor` saved in one profile's file must not wait for a
  broken file of another.
- **The watcher's own log records are dropped**, at every `log.filter`:
  `notify` writes paths into them.
- **No debouncer.** `notify-debouncer-full` pairs renames and follows
  each file. A look reads every file, so 100 ms of quiet is enough.
  Nothing uses the crate any more; it leaves the manifests in a change
  of its own.

Reason: a user who edits the file sees at once whether it says what they
meant. The files are few and small, so reading all of them is cheaper
than being wrong about which one changed.

### D540. The account manager has a page for each account (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the account manager to edit an
existing account: remove it from kyubi, switch it to Tor, deactivate it
on its homeserver, and manage its devices. Removing one was built, but
only a key opened it.

- **The page** of the selected account stands under the list, with a
  button and a key for each act: its connection (D541), its devices
  (D543), its encryption, its profile, and apart from them, last, what
  ends it here or on the server.
- **Two acts that sound alike are kept apart** (**proposed**). "Remove
  from Kyubi" and "Deactivate on the homeserver" stand in different
  places with a line each that says what happens to the account itself.
  Only the second is asked for by typing a word (D544).
- **The account's menu** is one menu, opened by a right click on the
  rail and on the account in the status bar. It has the everyday acts: a
  new Tor circuit, change the connection, devices, verification, move,
  mute, and remove, which opens the question and removes nothing by
  itself. Deactivation is not in it: it is reached from the account
  manager alone.
- **The homeserver is asked only for what the user opened.** Selecting
  an account sends nothing; its devices are asked for by their own
  button.

Not built, and listed in [TODO.md](../TODO.md): changing the password,
and the account's own name and picture.

### D541. Changing an account's connection restarts it in place (accepted; the choices listed as proposed are proposed)

An account's network policy was chosen once, when it was added (D310).
The user could change it only by removing the account and adding it
again, as a new device.

- **The order.** The account's actor is stopped and its end waited for.
  Its runtime ends with it, and with that every connection it had
  ([D233](#decision-records)). Then the registry is written. Only then
  is the account started, from the registry's own entry. No moment has
  both routes, and a crash at any point leaves an account that starts
  over one of the two.
- **A write that fails never brings an account back to the open.** If
  the new policy cannot be written, the account starts again only if the
  policy it had hides the address too; otherwise it stays stopped and
  the page says why (AE-3). It stays so for this run, also when it is
  moved or its profile is connected again, until the user asks for the
  connection it had. Nothing can hold it stopped past this run, since
  what could not be written is just that: the page says that the next
  start of kyubi uses the connection it had. What it starts with is read
  back from the registry, never assumed. A quit waits for a change under
  way to be written.
- **While it is not settled** the browser is not opened for the account,
  as for one whose connection is not known (LA-11), and
  `network.require_tor` turned on meanwhile counts for the actor that is
  about to start.
- **What is on offer** is what an add would offer for this homeserver
  (`policy_check`, NP-1 to NP-8), with the same warnings (AA-9). The
  form says that a homeserver keeps what it has seen: switching to Tor
  hides the address from now on, and not the connections before it, and
  the server still knows the account and its device. Leaving Tor is said
  to show the address to the server for good, beside the button that
  does it.
- **In place.** The account keeps its slot in the window, and its tabs
  stay open. The new actor takes over the old one's table of keys, so
  that a room, a thread or a person keeps the key the panels know it by.
  Rows are numbered anew and mapped by event, as when a timeline is
  built again. Each open panel then asks again. Drafts and the reading
  position stay. What was asked and not answered is asked again by the
  user; what waited to be sent goes on from the store (D320).
- **At once.** The user asked for it, so the restart has no random delay
  (D134), and a Tor helper that gave up is started again.

Not chosen: closing the account's panels and starting it in a new slot,
as a move to another profile does (D242). That is right for a move,
where the panels must not follow. Here it would cost the user every tab
for a new circuit.

### D542. "New Tor circuit" restarts the account on new SOCKS credentials (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for a way to switch an account's circuit,
as Tor Browser has one for a site.

- **Every account has circuits of its own already**, by its SOCKS
  credentials (`IsolateSOCKSAuth` for `tor-external`, the helper's slots
  for `tor`). New circuits come from new credentials. The credentials
  are part of the HTTP client, which matrix-sdk 0.20.1 does not let us
  exchange, so the account restarts as in D541 with its policy as it
  was. Its old connections end before a new one is made, and it never
  goes around Tor in between.
- **What it does not do**, which the page and the command's description
  say: the homeserver still knows the account, and the entry guard stays
  the same, as Tor intends. Under `tor-external` the user's own Tor may
  be set not to separate circuits by credentials (`NoIsolateSOCKSAuth`),
  which kyubi cannot see.
- **For one account.** No command does it for several at once (D11).
- It is offered only for an account under a Tor policy (AE-2).

### D543. The account's devices are listed on request, and can be renamed and signed out (accepted; the choices listed as proposed are proposed)

- **The list** is the homeserver's (`GET /devices`), asked for when the
  user opens it or presses Refresh. It gives each device's name, when it
  was last seen, and whether the account's identity signed it. The
  address a device was last seen from, which the server sends too, is
  shown only on request (**proposed**), since the list may be on a
  shared screen.
- **Renaming** any of them goes through what this device's name goes
  through: the core's `check_typed`, and a warning before a name that
  tells something of the user is sent.
- **Signing out** one device or all others. This device is never among
  them, whatever the list says: where it is not in the list, nothing is
  sent (AE-4 to AE-6). To sign out this one is to remove the account.
- **Asked first.** The question says what may be lost: messages whose
  keys only those devices hold, unless this account's key backup is on,
  and the way to verify this device, if it is not verified and there is
  no recovery key (AE-7). An unknown answer counts as the worse one.
  With the backup on, the question still says that kyubi cannot see
  whether those devices saved all their keys to it.
- **The password** is asked for by the server's own challenge, in the
  field the identity reset has (D390), and is kept nowhere. An answer
  that does not come is called unknown, never a failure (AE-10).
- **OAuth accounts** manage their devices on the server's account page.
  Kyubi shows its address and opens it under the rules of a login page:
  under Tor it is only shown, to be opened in Tor Browser (AA-7, AA-8).

This is most of "sign out everywhere". That command is then "sign out
all others", followed by removing the account, two steps the user takes
one after the other (**proposed**).

### D544. Deactivating an account is asked for by typing, and deletes nothing here (accepted; the choices listed as proposed are proposed)

- **Nothing is sent before the user typed the word** the question names
  (AE-8). A homeserver may ask for no password, or remember one given a
  moment ago, so the first request can already be the last.
- **The question** says that it cannot be undone, that the user ID can
  never be used again, that the account leaves its rooms, and that
  messages sent stay with those who have them. A box, off at first, asks
  the server to hide the messages from people who join later (`erase`).
- **Three ends**: deactivated, refused, or unknown where no clear answer
  came. An unknown end is told as such (AE-10).
- **What is stored here stays** until the user removes the account from
  kyubi, which the page then offers. Old messages may be all that is
  left of the account, and the two acts stay two.
- **OAuth accounts** are deactivated on the server's account page, as in
  D543.
- **Only in the account manager** and, while it has the focus, in the
  palette (D540).

### D545. The user may take a device's name away (accepted; the choices listed as proposed are proposed)

The owner asked for it on 2026-12-26: they cleared the name of a device
in the rename dialog and were refused with "the name is empty", though
kyubi gives its own devices no name. It amends D23, which never sent an
empty name. Kyubi still sends none by itself.

What servers do, tried live on 2026-12-26 with Synapse 1.167.1 and
tuwunel 2.1.0: `PUT /devices/{deviceId}` with no `display_name`, or with
`null`, leaves the name as it was, as the
[spec](https://spec.matrix.org/v1.19/client-server-api/#put_matrixclientv3devicesdeviceid)
says. With `""` the old name is gone and an empty one is kept: the
device list and the key queries of other users of that server then hold
`"device_display_name": ""`, where a device that never had a name has no
such field. Read in the source the same day and not tried: Synapse
leaves an empty name out of what it tells other servers
([`devices.py`](https://github.com/element-hq/synapse/blob/develop/synapse/storage/databases/main/devices.py));
continuwuity, against the spec, drops the name when the request holds
none
([`device.rs`](https://forgejo.ellis.link/continuwuation/continuwuity/src/branch/main/src/api/client/device.rs));
and an authorization server (MAS) gives a device its name when it logs
in and does not put it back later.

- **Only on purpose.** The rename dialog's button "Remove the name", and
  "Rename" with nothing in the field, ask first, past the warning that
  names are public. The question says that the homeserver will probably
  keep a blank name, which people on it can tell from no name, and that
  only signing in again gives the device none. Only the answer to that
  question sends anything.
- **No name where the server has a way to it.** Kyubi reads the device,
  and sends nothing if it has no name, or an empty one (**proposed**: on
  a server like continuwuity a request would turn the empty one into
  none). A name of white space alone is a name, and is taken away like
  any other. Else it sends a rename without a name, reads again, and
  only if the name still stands sends the empty one, and reads a last
  time. It then says which it is: no name, a blank one, or the old one
  still there. Each request goes out once at most. The first request is
  for servers like continuwuity (**proposed**; one request more on the
  others). So the empty name is sent only when the server answered that
  first request, by doing it or by refusing it. One that was lost on the
  way, or that the server or a proxy before it could not take just then,
  says nothing of what the server would do: kyubi then says that the
  name still stands, and the user can try again. An answer is one of the
  server's own with a status of 2xx, or of 4xx but for 408 and 429
  (**proposed**).
- **One at a time.** An account's renames and removals wait for each
  other, so that the empty name cannot wipe a newer one of the user's.
- **The rest stays refused.** A name of white space alone would look
  like none and still be one. The refusal says to leave the field empty
  instead (**proposed**).
- **The core decides** all of it (component 5, DN-18 to DN-21), and
  since this change also what it had proved and nothing asked: whether a
  typed name is sent (DN-9 to DN-17).

Reason: a blank name tells other people less than an old one, such as a
computer's name, and the user is the one to weigh that against standing
out. A refusal without a way on left them with neither.

### D550. The palette finds commands by words, and lists scattered letters only when no word fits (accepted as a feature; the choices listed as proposed are proposed)

The owner said on 2026-12-23 that the palette's search order was broken:
`logs` listed "Open accounts" and "Add an account" before "Open the
log", and after it eight commands that have nothing to do with a log.
The palette matched one string for each command, its title, the words
that find it, its group and its action's name in a row, letter by letter
(KT-9). `logs` was thus in "log out ... accounts" and in "close this
group", most of these scored the same, and equal scores stand in the
table's order. This replaces what D165 says of a query's order; its
order with nothing typed stands.

- **Words, not letters** (**proposed**). What is typed is cut into
  terms, and a title and its finding words into words, at spaces and
  punctuation; letters, digits and symbols such as an emoji stay. The
  hidden words that find a command are its own in the table, its group's
  and its action's name, without the module before it: `work` must not
  list each command whose action is `workspace::`. A command fits when
  every term fits one of its words, in any order: `log open` finds "Open
  the log".
- **How well a term fits a word** (**proposed**). Best when the word
  starts with it, the whole word or not, since a word is searched for
  while it is typed: `in` must not list each title with that preposition
  before "Invite someone to this room". Then when it is the word with a
  plural's `s` or `es` after it, for words of three letters or more, so
  that `logs` finds "log". Last when it stands inside the word, for
  terms of two letters or more, and in a title only.
- **What is seen comes first** (**proposed**). The two better ways in a
  title each come before both in a hidden word, and those before a term
  inside a title's word: 5, 4, 3, 2 and 1. A command's grade is the sum
  over the terms, each by its best word.
- **Equal grades** (**proposed**). First the commands whose title begins
  with the terms in the order typed, each at the start of its word, so
  that `close` finds "Close this tab" before "Open or close the selected
  message's details"; then those whose title has them so further on;
  then the table's order.
- **Scattered letters are the last resort** (**proposed**). Only when no
  command fits are the commands listed as before, by KT-9 to KT-11 over
  the one string, so that `opnlog` and a slip of the finger still find
  something. They never stand beside a command that fits. A query with
  `::` in it is an action's name and is looked for this way at once.
- **The core decides** (D15), in `kyubi_core::command_search`
  ([verification.md §122](verification.md#122-the-palettes-order)). The
  shell folds case and cuts the texts into words (EX-3).
- **Other lists keep their order.** The quick switcher, the navigator's
  filter and the pickers match one short name, where a name that has the
  letters together already comes first (KT-11). (Superseded by D551.)

Reason: the owner's report. VS Code's palette also matches words and
runs of letters and not scattered ones. Hidden words were added so that
"preferences" finds "Open settings", and must not outrank a title that
says what was typed.

### D560. Vim keys are a layer over the preset, and replace `vim-like` (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for real Vim keys, along the lines of
[keybindings-and-actions.md](plans/keybindings-and-actions.md): a
composer with modes in place of the `vim-like` preset, which nobody
uses, so that no alias and no migration are needed. This supersedes the
part of D101 that keeps `vim-like`, and D28 for good.

- **Two settings** beside `keymap.preset`: `keymap.modal` (`none`, the
  default, or `vim`) and `keymap.modal_scope` (`everywhere`, the
  default, or `composer_only`). `keymap.preset` has `kyubi` and
  `standard` left; a file that says `vim-like` has a value that is not
  known, and is told so. The plan's name `keymap.base` for it is not
  taken (**proposed**): the preset is what it was.
- **The layer goes on top** of the preset. A row of the preset that
  would delay a Vim key by being the start of it, or that sends a
  reaction on a key that moves in Vim, is left out while the layer is
  on.
- **The engine is Kyubi's own**, in the verified core (D15): the text,
  the caret, the pending keys and the command are plain data, and what a
  key does to a draft is a decision. A library was not chosen:
  `modalkit`, which iamb uses, brings its own text store and buffers,
  while the draft lives in gpui-base's field with its mentions, its
  input method and its accessibility.
- **Vim's keys are not GPUI bindings.** The composer's element hears the
  keys that no binding took and gives them to the engine. A binding, the
  user's too, therefore always wins, and no pending GPUI sequence can
  end up typed into the draft.
- **Helix** is not built; `keymap.modal` has room for it.

The behaviour is in
[ui-and-keyboard.md, Vim keys](ui-and-keyboard.md#vim-keys), and the
engine's properties are in
[verification.md §123](verification.md#123-vim-keys).

### D561. The modes of the composer (accepted as a feature; the choices listed as proposed are proposed)

- **Focus is still the mode outside text**, as the keyboard model has
  it: there is no mode of the window. Each composer has its own.
- **A composer starts in Insert** (**proposed**), and `enter` there
  sends, as without Vim's keys (**proposed**; the plan proposed a new
  line). iamb, siggy and vimgram send with it. `composer.send_key`,
  which is not built yet (Q318), is for those who want the new line, and
  `enter` in Normal always sends.
- **`escape` goes to Normal even while a completion menu is open**
  (**proposed**): Vim leaves Insert so, and a menu that opens by itself
  must not swallow the key. In Normal it cancels an edit or a reply and
  then goes to the messages, as the plan has it.
- **`k` leaves the first line for the messages, `j` does not come back**
  (**proposed**).

### D562. Vim's registers belong to an account, and deletes stay out of the clipboard (accepted; the choices listed as proposed are proposed)

- **An account's.** A register holds message content, and D134 and D351
  keep accounts apart, so the composers of one account share registers
  and no other account sees them. The clipboard is the one way across,
  with the question it asks.
- **A yank goes to the clipboard, a delete does not** (**proposed**).
  Vim users expect the first of most editors that imitate Vim; the
  second would leave every deleted word in a clipboard history, outside
  what Kyubi can delete.
- **In memory alone**, and never in a log, a snapshot or a key context.

### D563. Vim keys outside text (accepted as a feature; the choices listed as proposed are proposed)

- **No key sends something at once that moves in Vim** (**proposed**):
  the quick reactions on `h`, `l` and `d` and those on digits are off. A
  reaction is seen by others and cannot be unseen.
- **`r` reacts and `R` replies** (**proposed**), and `d d` deletes after
  a question.
- **Counts** repeat a key that moves, at most 500 times, and `3 g t`
  names a tab. A digit that a view binds for itself, as the log view its
  levels, is that view's (**proposed**).
- **In Insert the editing keys of Vim come before the preset's**
  (**proposed**): `ctrl-u` deletes to the line's start, though
  `secondary-u` attaches a file on Windows and Linux.
- **`:` is the command palette**, which finds commands by Vim's names
  too. A second command line beside it and the composer's slash commands
  would be a third place to type the same things.

### D564. The feature modules' `space` sequences are Vim's keys alone (accepted; the keys chosen are proposed)

The owner's answer to [Q202](open-questions.md#for-the-user) on
2026-12-25: this extends what D119 and D50 say of the core's `space`
sequences to the feature modules'. Until then `space p p`, `space v 1`,
`space r r`, `space o b` and `space o h` worked in every preset, because
a module's binding could not say which keymap it is for.

- **A module's binding names its keymaps** (`Layer` in
  `kyubi-feature-api`): every one, `kyubi` without Vim keys, `standard`,
  or the Vim keys. The Vim keys' own count only where they reach outside
  the composer (`keymap.modal_scope`). A test fails on a `space`
  sequence in a keymap without Vim keys, whoever binds it.

- **Two actions get keys of their own** (**proposed**):

  | Action | `kyubi` | `standard` | Vim keys |
  |---|---|---|---|
  | toggle an answer of the selected poll, end it | `v 1` … `v 9`, `v e` | `secondary-shift-v`, then the same | `space v 1` … |
  | browse the navigator's space, or the selected subspace | `b` | `secondary-shift-b` | `space o b` |

  Both act on what has focus, so `kyubi` has bare keys for them (D119).
  The digit chords are for spaces, tabs and rooms, so `standard` has a
  sequence for the answers that starts with a chord, as `ctrl-w` does
  there.

- **The others need none** (**proposed**). Pinning stays in the
  message's menu and the palette, as D119 has pins. Reporting is rare
  and is in the menus. The list of threads opens beside its timeline
  with `shift-t`; its own panel (D610) is in the palette.

- **The modules' other bare keys stay** in `standard`, as D840 left
  them: the owner was asked about `space` alone.

Reason: the owner had taken the `space` keys to be gone, and a leader in
a preset that has none is found by accident.

### D570. Text files show their beginning in the timeline and open in the media viewer (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for previews of text files in the
timeline, which open in kyubi as images do, over the whole window, with
syntax highlighting and a safe rendering of Markdown
([D571](#d571-a-markdown-file-is-drawn-through-the-messages-sanitizer-accepted-the-choices-listed-as-proposed-are-proposed)).

- **What counts as a text file.** The sender chooses a file's name and
  its declared type, so the two only say whether kyubi looks: a `m.file`
  message whose name has an extension of a fixed list, or whose declared
  type is `text/*` or one of a few others, *claims* to be text
  (`kyubi_core::text_file::text_claim`,
  [verification.md §124](verification.md#124-text-files)). Whether it is
  text is read from its bytes: UTF-8, or UTF-16 with a byte order mark,
  without a NUL. A file that claims to be text and is not keeps the card
  it had, and the viewer says so.
- **When one is fetched.** By the rules of image previews: `media_loads`
  is asked for the server that has the file, for the room it is shown
  in, and an unasked request waits its random delay (D11, D190). A
  preview loads by itself up to 256 KiB (**proposed**), and never where
  the event names no size, since a download cannot be stopped at a
  limit. Opening a file is the user's own wish and fetches up to 4 MiB
  (**proposed**). For a larger one the viewer opens too, says so and
  offers to save it.
- **In the timeline.** The file's card shows its first ten lines, in the
  monospace face, highlighted, each cut at the card's edge, and how many
  lines follow (**proposed**). Such a card is 560 design pixels wide,
  and any other 360. A card whose preview is held back, too large or not
  text looks as it did before this record. A click on it, `o`, and
  *Open file* in its menu open the viewer.
- **In the viewer.** The same overlay as an image's (D301), with its
  head, its buttons and its keys, and the arrows step through images and
  text files in the order the panel has them. Lines are numbered and
  wrap at the window's width, after a space where there is one
  (**proposed**: always). `j`, `k`, the paging keys, `g g` and `shift-g`
  scroll, text is selected with the mouse, and `y` copies all of it.
  Hint mode labels what the viewer shows and nothing under it, so a
  document's links have a way without the mouse.
- **What cannot be seen is named.** A control character, a character
  that turns the direction of the text round and one that has no width
  are drawn as their code point, `[U+202E]`, in another colour, so that
  a file cannot read otherwise than it is. The joiners and the variation
  selectors, which Persian and emoji need, are left to the font where
  they stand one at a time after a character they can belong to, and are
  named anywhere else: between Latin letters, and in a run, which is how
  code has been hidden in them (**proposed**, Q861). A copy has the
  characters themselves.
- **Highlighting.** By the file's name, as a code block's language is
  found (D136), on the background executor, up to 1 MiB and for two
  seconds at most (**proposed**). A line over 2,000 bytes is left plain,
  and so is everything after the time is up: syntect is driven by
  regular expressions, and the text is the sender's.
- **What the window gets.** The account's actor fetches, decrypts and
  decodes. The window gets a string that has passed the core's check,
  and never a server's bytes. It draws the string as text: nothing in a
  file is run, opened or fetched, and an HTML or SVG file shows its
  source.
- **Read in the main process, like message text.** A text file goes
  through the readers a message's text goes through (`comrak`,
  `html5ever`, `syntect`), so it stays where message text stays, within
  the bounds above (**proposed**). A picture is drawn from none of it.
  Its bytes are kept in the account's media store alone, which is
  encrypted, until the user saves the file.
- **Egress (D16).** No new host and no new kind of request: inventory
  row 3 in [privacy-and-security.md](privacy-and-security.md) now names
  text files.

Reason: the owner's request. One viewer keeps one set of keys, and a
name that only decides whether to look cannot make a program look like a
note.

### D571. A Markdown file is drawn through the messages' sanitizer (accepted; the choices listed as proposed are proposed)

- **One way in.** `comrak` turns the file into HTML, with the HTML
  written in it left as it is, and that goes the way a received message
  goes: the same parser and the verified sanitizer
  (`kyubi_core::rich_text::sanitize`), with its allowlist and its link
  schemes, under limits for a document in place of a message's
  (**proposed**: 65,536 spans and 1 MiB of text, at the same depth). So
  a file can show nothing that a message could not.
- **Nothing is fetched.** An image is its description, `[image: ..]`,
  put in its place before the sanitizer reads the file, which keeps a
  homeserver's images alone. A style, a script, a form or a frame is not
  drawn. Spoilers are shown and `details` are open: the file was opened
  to be read. What cannot be seen is named as in the source (D570).
- **Links behave as a message's do.** The core's `link_action_for`
  decides with the account's network policy; the question it asks before
  a browser opens is drawn in the viewer, with the whole address. A
  relative link is text, since there is nothing it could open.
- **Rendered first, source at a key.** A Markdown file opens rendered,
  and `m` or a button goes between that and its highlighted source
  (**proposed**). The card in the timeline shows the source.
- **Bounds.** A file over 256 KiB, one nested deeper than 64 levels, and
  one with more than 2,000 pieces of raw HTML are shown as source alone,
  with a word that says why (**proposed**): html5ever's time grows with
  the square of the depth, and the sender chooses the file. A paragraph
  over 8 KiB and a block of code over 32 KiB are drawn in parts, since
  the text system lays one out whole: one of 255 kB held a development
  build up for 3.5 s, and for 0.3 s in parts (measured 2026-12-23 in a
  cloud container). A table is drawn in parts of about 2,000 cells for
  the same reason. The counts are of the markup as people write it, and
  markup made to mislead them can, so html5ever is given the HTML in
  pieces of 256 bytes and stopped at 524,288 nodes or after 5 s
  (**proposed**), which shows the source too.

Reason: the owner asked for a safe rendering. The sanitizer is the part
of kyubi that already decides what foreign markup may show, and it is
proved; a second renderer would be a second thing to get wrong.

### D580. Kyubi says that a file gives something away, and what only where that does no harm (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for a way to see the metadata in received
media: friends can then warn each other of a leak, and a moderator can
see what has to be deleted. The worry was that a client which calls
itself private would lay open everyone who makes a mistake. Agreed that
day: kyubi names the *kind* of what a file holds, and shows the value
only where it does little harm or where the file is the user's own.

- **The kinds.** A place, a time, a serial number, a person, the
  software, a small copy of the picture, other data, the camera, the
  lens and the exposure. What says nothing of anybody is not named:
  orientation, resolution, colour profile, format versions
  (**proposed**); a profile inside the EXIF block itself, which cameras
  do not write, counts as other data. The core gives each EXIF tag its
  kind from a table: the camera, the lens and the exposure are closed
  lists of named tags, and a tag that is in no list is other data, so a
  value kyubi does not know is never one that is shown.
- **Values.** Of somebody else's file the camera, the lens and the
  exposure are shown, with a note that they can tell which phone or
  camera was used and can link pictures of one person. Every other kind
  is named without its value, and the panel says that kyubi holds it
  back. Of the account's own messages every value is shown. "Own" is the
  account of the panel: a message of another account in the same profile
  counts as somebody else's, since showing more there would link the two
  (D11).
- **Where.** In the message, under its file, once the user asks for it
  (`media::ShowDetails`). The timeline does not point at anyone's
  mistake by itself; the one exception is D582's.
- **What is read.** JPEG, PNG, WebP, HEIC and AVIF images by their EXIF
  block, and MP4 and QuickTime videos by their track metadata, with the
  parsers that already read what the user sends. XMP, IPTC, comments and
  text chunks are named as other data and not read (**proposed**), and
  the panel says that they may hold more. A file whose metadata cannot
  be read counts as holding other data, never as clean, and so does one
  whose block names more than 4,096 entries or 1 MiB of values, which is
  not read (B580). Audio, documents and archives are not covered yet
  ([TODO.md](../TODO.md)).
- **Others' files are never fetched for this.** Somebody else's file is
  read only when it is on this computer whole: opened in the viewer,
  previewed from the file itself, or saved while its details are open
  (what is saved is not kept by the account, D300). A thumbnail carries
  none of this, and the panel then says that the picture has to be
  opened first. The account's own pictures are fetched to be checked
  only where the user wants it (D581).
- **Values stay in the window.** They are in no log, snapshot,
  notification or `Debug` output, and nothing about them is written to
  disk. The account's actor applies the rule, so a value that may not be
  shown never reaches the UI.

The core decides which value is shown (`kyubi_core::exposure`,
[verification.md §125](verification.md#125-what-a-file-gives-away)).

Reason: a friend or a moderator needs to know that a picture says where
it was taken, not where that is. Naming the kind still tells an
opportunist which file to save and look into. Asking for it one message
at a time limits that and does not remove it; whoever wants every
picture's metadata can write a bot without kyubi. Rejected: showing
everything, since it turns a mistake into an address in two clicks; and
showing nothing, since then nobody warns anybody.

### D581. Kyubi warns of the user's own media, and helps to warn others (accepted; the choices listed as proposed are proposed)

- **The user's own.** When a message of the account's own holds any of
  D580's kinds, camera, lens and exposure included, a line under it says
  so, with buttons for the details, for deleting the message and for
  hiding the line until kyubi quits. It covers what was sent from other
  clients too. Only the user sees it.
- **The setting.** `privacy.media.check_own`, for a profile, an account
  or a room: `never`; `downloaded`, which looks at files that are here
  anyway; `fetch`, which also downloads the account's own pictures to
  look at them. The default is `downloaded`, the owner's answer of
  2026-12-23 ([Q870](open-questions.md#for-the-user)): kyubi downloads
  nothing by itself only to check it. The timeline mostly gets a
  thumbnail, which carries nothing, so most photos sent from other
  clients are not checked. The owner wants a button in the privacy
  dashboard that downloads and checks them; it is not built yet
  ([TODO.md](../TODO.md)).
- **What the download shows.** The homeserver has the file already, but
  it sees the whole of it fetched by a client that drew only a
  thumbnail, and that is a habit by which kyubi can be recognised (D23).
  To soften it, under `fetch` a picture is fetched once and kept in the
  account's media cache, one at a time for each account, and each waits
  a random time of half a minute to five minutes first (**proposed**),
  so that neither the thumbnail's request nor a screenful of pictures is
  followed by a burst. After the wait the rules are asked again, since
  the setting or the room may have changed. A picture whose fetch
  failed, or that the cache has dropped since, is not fetched again
  until the account starts anew. What was sent from this computer is
  read from the copy kept here, and nothing is fetched for a message
  that was deleted meanwhile. The pattern is weaker for it and not gone,
  and the setting's description says so. A fetch follows the rules of a
  preview: `media_loads` without a click, and at most 8 MiB, both as the
  event declares and as it arrives; one that declares no size is not
  fetched. A picture is an image message, or a file message that
  declares an image type, which is how a client sends an original,
  unless it declares a type kyubi does not read for this: it reads JPEG,
  PNG, WebP, HEIC and AVIF. An image message that declares no type
  counts. A sticker does not: it is mostly a pack's, and sent many
  times.
- **Deleting** is the ordinary question before a deletion (D250). The
  details say that whoever has saved the file keeps it.
- **Telling the sender.** `media::TellSender` opens the direct chat with
  them, asks first where there is none, and puts a draft into its
  composer that names the kinds and none of the values. Nothing is sent
  until the user sends it. A draft that waits there is kept, and the
  text goes after it. It is offered only in the open details, so that a
  button does not mark a message that D582 leaves alone.
- **A tally**, for the privacy dashboard: how many of an account's own
  files were looked at since kyubi started, how many hold a place and
  how many only something else. It is in memory alone, and never claims
  that the rest are clean. A file of a type kyubi does not read is not
  in it.

Reason: this is the part that helps most and cannot be turned against
anyone. A warning sent by kyubi itself would be a message the user did
not write.

### D582. Moderators may mark messages that give something away, where they turn it on (accepted; the choices listed as proposed are proposed)

`privacy.media.mark_exposed`, off by default, for a profile, a space, an
account or a room. In a room where it is on **and** the account may
delete other people's messages, a message whose file holds one of the
kinds D580 names without a value gets a note in its head, as an edited
or a pinned message does. The account's own messages get none, since
D581 warns of them. The camera, the lens and the exposure alone give no
mark (**proposed**). The note names no value, says so to the moderator
alone, and covers only files that are here whole (D580). Where the
setting cannot be read, there is no mark.

Reason: a room that cares about this needs to find such messages without
opening each one. Without the power to delete them, a mark would only
point at people.

### D583. What an uploaded file is called is a setting, and a choice for each send (accepted; the choices listed as proposed are proposed)

Every picture kyubi sends is `image.jpg`, so whoever saves several from
one room gets a pile of the same name. The names planned on 2026-12-09
were never built. The owner asked for them on 2026-12-23.

- **Four ways.** `privacy.attachments.filename_mode`: `neutral`, the
  name of the type, as until now (AT-1); `random`, sixteen hexadecimal
  digits drawn for each upload; `hash`, the first sixteen digits of the
  SHA-256 of the file; `original`, the name the file has on the user's
  computer. The first three never read that name. The extension is the
  one of AT-1's list, or `bin`.
- **The hash is of what is sent**, after the metadata is removed, the
  picture is turned upright and written again. A hash of the original
  would tell whoever holds the original that this is it. Now they would
  have to put it through the same steps with the same settings first,
  which a program that writes pictures as kyubi does allows: it is
  harder, not impossible. A file that is sent unchanged (a PDF, a text,
  anything while `strip` is off) has the hash of the original all the
  same, and the review dialog says so there
  ([Q871](open-questions.md#for-the-user)).
- **SHA-256, and as many digits as a random name has** (**proposed**). A
  hash that few programs use would say which client sent the file (D23),
  to anyone who tries it on the bytes. The two kinds of name look alike,
  so a single file does not say which was chosen, but the hash can be
  tried here too. Sixteen digits are 64 bits: enough that two files of a
  room do not meet by chance.
- **Neutral stays the default.** A hash is the same wherever the same
  file is sent, so anyone who sees the name twice can tell that it is
  the same file, in two rooms or from two accounts, also where they see
  only the names, in a list of saved files or a screenshot. A random
  name does not say that. Both differ from what other clients send.
- **In several rooms at once** (D232) the way is the one chosen for the
  file, and with `random` each room's copy gets a name of its own. The
  question then says that each room gets another random name, in place
  of a name.
- **For each send** the review dialog has the choice, and starts it at
  the room's setting. It shows the name that will be sent.
- **No bytes, no name.** Where the system gives no random bytes, or no
  hash of what is sent is at hand, the core gives no name for that way,
  and nothing is sent under a made-up one.
- **For files from the message field.** A voice message, an avatar, a
  sticker and a pack's image keep the names they have. So does the file
  a long message becomes, `message.md` or `message.txt` (D670).
- **It replaces `privacy.attachments.keep_filenames`.** That key is
  known no longer: a file that still holds it is read as before, with a
  note that no setting has that name, and the default is the safer of
  its two values. Safety order: `neutral`, `random`, `hash`, `original`.

The core writes the name from the way, the type and the bytes the shell
gives it (`kyubi_core::attachment`,
[verification.md §17](verification.md#17-attachment-decisions)).

Reason: names that differ help the receiver, and which of the ways to
pay for is the sender's choice.

### D584. The user can have older pictures downloaded and checked (accepted; the choices listed as proposed are proposed)

D581 looks only at what is on this computer, so most photos sent from
other clients are not checked. The owner chose that on 2026-12-23
([Q870](open-questions.md#for-the-user)) and asked for the download as
something the user starts, with a button in the privacy dashboard.

- **What it covers.** One account's own pictures, by D581's meaning of
  the word, in the messages kyubi has stored for the account's rooms: it
  asks the server for no older message. Newest first in each room. These
  are the pictures it found there when it was started: one that is sent
  or drawn later is not covered, also while the check runs. A picture
  that is on this computer is read at once and downloaded by nobody; one
  that is not is downloaded, read, and kept in the account's media
  cache, as under `fetch`.
- **What stays as it is.** A room whose `privacy.media.check_own` is
  `never` is left out: the user said so there. One whose setting cannot
  be read is left out of the downloads, since kyubi cannot tell. At most
  8 MiB for a picture, each asked for once in a check, one at a time,
  and nothing for a message that was deleted. A picture whose download
  failed is asked for again only when the user starts another check
  after that: with no connection the whole check fails, and only the
  user knows when it is worth another try. One that is too large is the
  same at every try, so no check asks for it again. The setting, the
  room and the message are looked at again before each download.
- **What the user's press changes.** While the check runs, `downloaded`
  counts as `fetch` for the pictures it covers, and for no other. The
  press is also the click that a room asks for where media loads only on
  one. Both hold for the check's own downloads: a message that is drawn
  downloads only what it would without a check.
- **It is quicker than `fetch`.** The waits of D581 hide a habit the
  user did not ask for. Here the button has said that the server sees
  the downloads, and a hundred pictures would take about four and a half
  hours on average. So each download waits two to ten seconds, drawn at
  random (**proposed**): enough not to be a burst.
- **The user sees how far it is and can stop it.** The dashboard says
  how many pictures a check would download, and never that the rest are
  clean. While the check runs, it says how many are left. A stop starts
  no further download; one that is under way ends. The check also ends
  when the account stops, and is not taken up again by itself.
- **Actions.** `media::CheckOlderPhotos` and
  `media::StopCheckingPhotos`, each for one account, so the palette and
  `kyubi-ctl` have them too (D25). What was found counts in D581's tally
  and in the line under each message.

Reason: only the user can weigh what the server learns against what a
check would find, and the button is where they can be told both.

### D590. The privacy dashboard: one view of what the profile's accounts give away (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the privacy dashboard to be built, by
its [plan](plans/privacy-dashboard.md) and the design mockup
([design/mockups/workspace.html](design/mockups/workspace.html), the
privacy scene).

- **One view for the window's profile** (D134, D240). It lists what is
  exposed as findings, each with who can see it, how serious it is and a
  button that leads to the remedy. Above them stands one line per
  account: how it reaches its homeserver, and what the homeserver says
  it saw.

- **Two sources, kept apart.** What kyubi knows by itself (settings, the
  registry, room lists, the device names and signatures the crypto store
  already has) is always up to date and sends nothing, so there is no
  button to run a local audit (the mockup has one). What only the
  homeserver knows is asked for by the user (D591). An account that was
  not asked says so, and the view never says that nothing is exposed: it
  says what it looked at.

- **How serious** a finding is follows from who can use it
  (**proposed**). *High*: it links accounts of two profiles, which are
  meant to be unlinkable (D134), or says who or where the user is to
  people outside. *Medium*: it narrows that down, or is easy to do away
  with. *Info*: worth knowing, and may be wanted.

  | Finding | Severity |
  |---|---|
  | Accounts of this and another profile come from one address (both direct, or one proxy) | High |
  | An account of another profile has the same display name | High |
  | An account of another profile is on the same homeserver | Medium |
  | An account of another profile is in some of the same rooms | Medium |
  | Accounts of this profile share an address, a display name, a homeserver or rooms | Info |
  | A device's public name holds this computer's name, the user's name on it, the account's user name or its homeserver | High |
  | A device's public name says which app or system it runs | Medium |
  | A device has some other public name | Info |
  | Another device was not seen for 90 days, or is not signed by the account's identity | Medium |
  | The profile publishes a time zone, which kyubi never does | High |
  | Email addresses or phone numbers are bound to the account | Info |
  | Direct chats without encryption | Medium |
  | A setting is less safe than kyubi's default, here or in single rooms | Medium |
  | The user's own pictures say where they were taken, as far as kyubi looked at them (D580) | High |
  | They carry only other data, such as the camera | Medium |
  | The key pool is on for several accounts of the profile, which is the default (D46) | Info |

  The mockup calls one homeserver for two accounts of one profile
  Medium. D134 made the profile the boundary since then, so within one
  it is Info.

- **Another profile is never named.** A finding across profiles says
  that an account of another profile is concerned, not which account nor
  which profile: the window is one profile's, and may be on a shared
  screen. The remedy is to act on the account that is here.

- **Findings that several accounts share stand once**, with all the
  accounts named, instead of once per pair. Shared rooms are one line
  for the whole profile: how many rooms hold more than one of its
  accounts, and which accounts those are.

- **A device that cannot be signed** counts as not signed: a session of
  the account that has no device keys at all, as the homeserver's list
  shows it, is as unvouched for as one that nobody signed. Where kyubi
  does not know the account's identity it says nothing.

- **The comparison is made in memory**, between hashes, and only a
  dismissal is written to disk, sealed (D593). An account of a profile
  that was not active since kyubi started has no known name and rooms,
  which the view says; its homeserver and its route are in the registry.

- **What the dashboard changes itself** is a setting back to its default
  (D592) and the published time zone. Devices, the connection and
  encryption belong to the account manager (D540), and the buttons lead
  there.

- **The status bar** says how many High findings are open, in the
  warning colour, and nothing at zero (**proposed**; the plan's first
  open question). A press opens the dashboard with those findings
  listed.

- **The core decides** what is a finding, how serious it is, what a
  dismissal covers (D593) and what the status bar counts, from numbers
  that stand for names (`kyubi_core::privacy_audit`,
  [verification.md §126](verification.md#126-the-privacy-audit)).

Addresses, names of devices, bound addresses, user IDs and homeservers
are drawn, and are in no label, accessibility ID, snapshot or log (D22,
D92).

### D591. The dashboard asks a homeserver only when told to, for one account at a time (accepted; the choices listed as proposed are proposed)

- **Nothing on opening**, nor when a view comes back with its window.
  The *Check* button of an account sends three requests to its own
  homeserver: its devices (`GET /devices`), its own profile and the
  addresses bound to it (`GET /account/3pid`). *Check all* lets the
  accounts of the profile take turns, with the same random gaps between
  them as "Mark all read" has (D431).
- **An answer is kept in memory** until the account leaves the window or
  kyubi ends, with the time it came. How long a device was not seen is
  counted up to that time, not to now.
- **What the homeserver last saw** is the address and the time it gives
  for this device. The address is drawn masked until the user asks for
  it, and is masked again when the window loses the focus
  (**proposed**). A masked address keeps nothing of itself: the mockup's
  first two parts of an IPv4 address name the provider, and often the
  region. A homeserver may leave the address out or give that of its own
  proxy, and the time may lag, which the view says.
- **No third party is asked.** Looking up an address, and asking an
  outside service what address it sees, come with the plan's third phase
  and their own review (D16).

### D592. A relaxed setting is one less safe than its default (accepted; the choices listed as proposed are proposed)

- **Every setting with a safety order** that is tagged `privacy`,
  `security` or `network` is compared with its default by that order
  (SR-3). A setting registered later is covered without a change to the
  dashboard. A setting stricter than its default is no finding, nor is a
  default that is not the strictest value: the defaults are kyubi's own
  recommendation, and the dashboard shows where the user left it.
- **Per account**, as the setting resolves for the account outside any
  room. Rooms and spaces that set a less safe value of their own are
  counted, not named.
- **Restore the default** undoes every place that loosens the setting
  for the profile's accounts: a value in an account's or the profile's
  file is taken out, and over one in the application file, or in a
  profile this one extends, the profile gets the default as its own
  value, so that the other profiles stay as they are (**proposed**).
  Only a profile that extends this one follows it, as the user set it
  up. What a policy, the command line or a session toggle holds is left,
  and the answer says so: a toggle holds for the whole process, so
  clearing it would reach other profiles. Rooms' own values are taken
  out by a button of their own, since each was a choice for that room;
  `enter` never presses that button. A room that sets such a value in
  two places, one of them a text file or a condition, is left to the
  user.

### D593. A finding can be dismissed until it gets worse (accepted; the choices listed as proposed are proposed)

- **Dismissed findings** leave the list and the status bar's count. A
  line at the foot says how many there are and shows them again, each
  with a button to bring it back.
- **What a dismissal covers** is that finding for those accounts and no
  more. It comes back when another account joins it, one of another
  profile included, when its number grows (more bound addresses, more
  rooms with a value of their own), when it becomes more serious, when
  what the accounts have in common is another address, name or
  homeserver than before, or, for a device, when its name changes or it
  has a reason it did not have. That accounts share more rooms than
  before, or share them with another account of another profile, does
  not bring it back (**proposed**): that changes with every room joined.
- **Kept with the profile's window** in the sealed `windows.enc` (D32),
  by hashes alone: of the accounts' `acct-id`s, and of what they are
  about, a device's ID and name, or the address, name or homeserver in
  common. An account that is removed or moved to another profile takes
  its dismissals with it.

### D594. The user can pause an account, and it stays paused until the user connects it (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the privacy dashboard's plan to be
built. This is its second phase, with D595 and D596. The plan is of
2026-12-09, before [D134](#decision-records) made the profile the unit
that connects and the boundary between accounts that must not be linked;
where the two differ, these records follow D134.

- **Pausing ends the account's actor** and with it its runtime and every
  connection ([D233](#decision-records)). Nothing of a paused account is
  left that could ask or send. Pausing one that is signed out or locked
  keeps it from starting too. No switch in a running account stands for
  a pause, since every new feature would have to obey it.
- **The registry keeps it.** A pause clears the entry's `enabled`, so
  the account starts paused after a restart and when its profile is
  connected again (AS-9, AS-12). Only the user connects it.
- **In place**, as a change of the connection is
  ([D541](#decision-records)): the account keeps its slot, its tabs, its
  drafts and what its panels show. A paused account whose connection is
  changed (D541, D542) stays paused. A panel opened while it is paused
  says so and offers to connect. Reading a paused account's stored
  history is left for later (**proposed**), since the store is opened by
  the client that also connects.
- **At once, one account at a time.** The user asked for it, so nothing
  is delayed (D134), and no command pauses several (D11).
- **What waits to be sent waits on.** Where something does, the question
  before the pause says how much. Without it there is no question, since
  connecting undoes a pause.
- **Where**: `account::Pause` and `account::Resume`, with a key, in the
  palette, the account's menu and its page; and in the dashboard, on
  what accounts of two profiles have in common.

Reason: two accounts that are connected at the same time can be compared
for as long as both are, which no delay at the start changes. Until now
the only way to take one of them off was to disconnect its whole
profile, or to remove it.

### D595. An account has a start mode (accepted as a feature; the choices listed as proposed are proposed)

- **`accounts.start_mode`**, for an account: `auto`, the default,
  connects with its profile; `paused` starts paused each time;
  `on-demand` starts paused and connects when the user turns to it.
- **What turning to an account is**: the user moves the focus into one
  of its panels, opens one, or chooses the account in the navigator or a
  switcher. A window that comes back with its panels, a window that gets
  the focus from the system, a notification and a pointer that passes
  over are not. A doubtful case connects nothing.
- **`accounts.idle_pause_minutes`**, for an `on-demand` account, off by
  default (**proposed**): it pauses that long, and a random time of up
  to a quarter as much again, after one of its panels last had the
  focus. Without the random part the account would leave at a
  recognisable distance from the moment the user turned to another. Not
  while it sends, uploads, verifies or recovers something, and not while
  one of its panels has the focus in a window the user is in: once
  another application is in front, the time runs. With this on, what
  arrives meanwhile is neither fetched nor notified, which the setting
  says.
- **The user's own word goes first.** An account paused by hand (D594)
  is not connected by turning to it: it shows its button. One connected
  by hand under `paused` stays connected until its profile is
  disconnected.
- **Not known is paused.** An account whose start mode cannot be read
  starts paused and says why.

### D596. Profiles can be kept from running at the same time (accepted as a feature; the choices listed as proposed are proposed)

- **Profiles, not accounts.** The plan had groups of accounts. Within a
  profile kyubi promises nothing about timing (D134), and accounts that
  must not be linked are in different profiles, so the group is one of
  profiles.
- **`privacy.timing.apart`**, for the application: a list of groups of
  profiles, empty by default. It stands in a file as plain text, as the
  profiles' names do (D241).
- **At no time do two of a group run.** Connecting one while another
  runs or is still stopping asks first: disconnect the other, or leave
  it. Where several are in the way, one yes disconnects all it names,
  one after another with random gaps, as a quit does (D134). After a
  yes, and once the other's last account has stopped, a random wait
  begins, by default between 5 and 30 minutes (**proposed**). The list
  of profiles shows that it waits and how long it still takes. A wait
  follows every end of the other, one by hand too.
- **"Connect now"** ends the wait, and says what it gives away. It never
  makes two run at the same time.
- **One profile waits at a time** (**proposed**). Asking for another one
  that has to wait ends the first wish, and the answer says so. Two
  waits that end together, as after the computer slept, would connect
  two profiles in one moment (D134).
- **A change of the setting disconnects nothing.** Two profiles that it
  puts in one group while both run go on until the user disconnects one,
  and then never run together again.
- **Launch** connects one profile (D241) and so meets no other. That
  another ran a minute before kyubi was closed is not known: kyubi keeps
  no record of when a profile ran, which would be a trace of its own
  (**proposed**). The setting says so.
- **It acts on nothing by itself.** The other profile is disconnected by
  the user's answer alone, and a wait that ends connects only what the
  user asked for, in this run.
- **What it does not hide** is said beside the setting: whoever sees
  both still sees that one goes when the other comes, and what both do
  over weeks.

### D597. An account that rests is shown by its name (accepted)

Until 2026-12-25 the session of a paused account was not read when kyubi
started, so the account stood in the window as "Account 1" with the
number for a picture, and an account that starts on demand (D595) looked
like that at every start. Nobody can choose which account to turn to by
that.

Its store key and its session are now read as those of any other
account, for the user ID, and dropped at once. Its database stays
closed, no client is built, and nothing is sent. Whether it rests does
not depend on what was read (CW-1): one whose keys cannot be read rests
all the same, under its label.

Its rooms and messages are not shown while it rests, since that would
need its database. The navigator says so and offers *Connect*.

Reason: the user ID is what an account is known by (D96). It is on the
screen whenever the account is connected, and reading it gives away
nothing outside this computer.

### D598. The privacy dashboard opens with `secondary-shift-y` (accepted)

Its only key was `space o y`, which since D119 and D560 exists with
Vim's keys alone, so by default the dashboard had no key. It has a chord
now, as D119 asks of what acts on the whole app: `secondary-shift-y`, in
both presets and in text too. The letter is the one it has among Vim's
keys, and no other chord of kyubi, of its text fields or of a familiar
chat client uses it. `secondary-shift-p` is the palette's.

### D599. The privacy dashboard has a button in the window bar at all times (accepted)

2026-12-25. The owner asked for a permanent button: in the status bar if
the dashboard opens in the bottom dock, beside the window's own buttons
if it opens as a tab or a split. It opens as a tab, so the button stands
in the window bar, left of the settings button.

It is a plain shield. While a High finding is open it is the warning
shield with their number, and a press then opens the dashboard with
those listed. The button that the status bar had only at such a time
(D590, proposed there) is gone, since one place is enough.

### D600. How thick the icons' lines are is a setting (accepted)

The owner asked on 2026-12-23 whether the thickness that
[D210](#decision-records) gives Lucide's icons can be changed while
kyubi runs. It can: `assets.rs` puts the stroke into each file as GPUI
asks for it. `appearance.icon_stroke` now says which. D210 stands, and
its stroke of 2.4 is the default.

- **A percentage of the set's own thickness**, 120 by default
  (*superseded by D601 on 2026-12-23: 100*). 100 is the stroke of 2 on a
  grid of 24 that Lucide draws with. A whole number gets the settings
  editor's number field with its bounds, and keeps its meaning if icons
  ever come from another set that is drawn in lines.
- **From 50 to 200.** Thinner lines are fainter than one pixel on most
  icons, and thicker ones fill the gaps of small icons.
- **At once.** GPUI keeps a drawn icon by its path and size, and asks
  for the file only the first time. The thickness is therefore part of
  the path (`kyubi/lucide/pin.svg#120`), and an icon drawn before is
  drawn afresh when the setting changes. The window's own buttons on
  Windows follow it too. The mark (D129) is no line drawing and stays as
  it is.
- **For a profile at most**, as the rest of `appearance` (D145). It is
  one value for the process, so what
  [Q424](open-questions.md#settled-by-a-test-or-prototype) says of the
  theme holds for it.

The name leaves `appearance.icons` free for a choice of icon sets, which
is still open ([TODO.md](../TODO.md)).

Reason: how heavy an icon should look depends on the screen, its scale
and the eyes in front of it, and the stroke was already set in one
place.

### D551. One rule says how well a name fits what is typed: exact, start, word, inside, then scattered letters by how close they stand (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that exact matches stand before fuzzy ones
in the `@` menu, the palette and the room switcher, that close fuzzy
matches stand before far ones, and that people to mention are listed by
who was active last. Until now one point for each letter found, two for
one directly after the letter before it and three for a match at the
start made the score (KT-11): a gap cost nothing however long it was,
the start of a later word counted for nothing, and an exact name scored
as one that only starts so. This replaces that score, and what D370 says
of names standing before other words whatever the match is worth.

- **How a text fits** (**proposed**), the best way first: it is what is
  typed; it starts with it; one of its later words starts with it; it
  has it in one piece inside a word; it has its letters in their order
  with others between them. Of two texts with scattered letters the one
  whose letters stand closer together comes first: the fewer characters
  from the first letter to the last.
- **Loose matches** (**proposed**). Scattered letters that take more
  than twice the length of what is typed are loose. They are listed only
  when nothing fits better, so that a slip of the finger still finds
  something.
- **A name and what else finds it** (**proposed**). A person has a user
  ID beside the name, a room its alias and its account's label. The
  order is: the name is it; the name starts with it; the other text is
  it; a later word of the name starts with it; the other text starts
  with it; it is inside the name; a later word of the other text starts
  with it; it is inside the other text; then scattered letters, close
  before loose and the name before the other text in each. So a user ID
  typed in full stands before a name that has the letters somewhere, and
  an account's label, which finds all its rooms, stands behind the names
  that hold what is typed.
- **Signs before a name** (**proposed**). When what is typed begins with
  a letter or a digit, a name is read from its first letter or digit on,
  so that `gen` starts "#general" and a name with an emoji before it.
- **Equal matches** keep the order they are given in, which is by recent
  use: people by when they last wrote, rooms as with nothing typed
  (QS-4). There "the rest as given" is the rooms of all accounts
  together, the one written in last first, where it was each account's
  rooms after another's.
- **When somebody last wrote** is read from the messages the panel has
  loaded, as before. The owner confirmed this on 2026-12-23. People who
  wrote nothing there follow by name.
- **Where it holds.** Every list that asks `kyubi_core::keys`: the
  switcher, the new-tab panel, the navigator's filter, the pickers of
  rooms, layouts and profiles, the composer's menus, the emoji, and the
  palette where no command fits by words (D550).
- **Not done.** Letters typed in the wrong order find nothing.

Reason: the owner's request. Classes instead of points, because points
let a long scattered match outweigh a short exact one, and because each
class can be said in a sentence and checked by eye.

### D601. Icons are as thick as Lucide draws them by default (accepted)

The owner chose it on 2026-12-23, once the thickness could be set and
six values were side by side. `appearance.icon_stroke` is 100 by
default, Lucide's stroke of 2 on a grid of 24. It supersedes D210's
heavier stroke of 2.4, which was a default of 120 in D600; the rest of
both stands. Whoever set a value keeps it.

Reason: the owner's preference. Lucide's icons are designed at that
weight, and a user who finds them faint can make them thicker.

### D610. A room's sidebar holds one list, its members or its threads (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the room's threads to be listed inside
the room, in the sidebar the member list uses, and for a thread itself
to open in a split or in a tab, as the setting says.

- **One sidebar, one list.** A timeline panel has one sidebar, at the
  right of its messages. It holds the room's members or the room's
  threads, never both: showing one puts it in the other's place. Each
  timeline panel has its own, and which list it shows is saved with the
  window and with a saved layout, as the member list's was (D118, D480).
- **The Threads button** of the room's header shows and hides the
  threads (`threads::ToggleList`), as the Members button does the
  members. `shift-t` (`threads::FocusList`) shows them and sends the
  keys there, as `shift-m` does for the members; there `shift-t` hides
  the list again and `escape` goes back to the messages. (The keys are
  proposed.)
- **A thread opens where `threads.open_in` says** (D17, D60, D330), from
  the sidebar as from its root's row, since both are the timeline's: in
  the split beside the room, which is the default, or in a tab of the
  room's group. The setting is not a new one. The list stays, with the
  thread that was opened marked in it.
- **The thread list keeps its own panel too** (proposed). `space o h`
  with Vim keys (`threads::OpenList`) opens it as `space o m` opens the
  members, for a user who wants it in a dock or beside several rooms
  (D17).

Reason: a list in a panel of its own took the room's place or half the
window, and left the room it belongs to. Someone from another chat app
looks for the threads in the room (D200).

### D611. In a narrow panel the sidebar shows while it has the keys (proposed)

A thread that opens in a split halves its room's panel, which then has
often no room for the messages beside a sidebar. Since 2026-12-23 a
sidebar there lies over the messages. A list that stays over them after
a thread was chosen from it would cover the room the thread belongs to.

- **Where both fit**, the sidebar stands beside the messages, whoever
  has the keys.
- **Where they do not**, it lies over the messages while it has the
  panel's keys, and is not drawn otherwise. It is not closed: it is back
  as soon as the panel is wide enough, or gets the keys.
- **A press on a list's button** hides that list if it is drawn, and
  otherwise shows it: beside the messages without taking the keys, and
  over them with the keys, since it would not be seen without. A list
  that is held and not drawn is therefore shown by its button, not
  closed by it. The button is drawn as on only while its list is drawn.
- **The keys' own action** (`FocusList`, `FocusMembers`) shows its list
  with the keys in every case.

What a press leaves and whether the sidebar is drawn are the core's to
say (D15), in `kyubi_core::room_sidebar`; whether both fit is the
shell's, from pixels.

Reason: a dock that does not fit does the same: it yields and comes back
when it is asked for ([ui-and-keyboard.md](ui-and-keyboard.md#regions)),
so there is one behaviour to learn.

### D612. A thread has one header (proposed)

A thread stood under two bars: the panel's header, which named the room
once more, and a strip of the thread's own with its buttons.

- **Where a panel has a header**, the thread's part is in it: "Thread",
  the first line of the message it hangs on, and the thread's own
  buttons (follow, mark read, show in the room, the room's threads).
  Where tabs take the header's place, the same stands in one bar under
  them. The list of threads in a panel of its own does the same.
- **A thread's tab says which thread it is**: "Thread · " and the first
  line of that message, or the room's name until it is known. Several
  threads of a room side by side had one title.
- **The writer's name is not in the header**, but in its accessible
  label: the thread's first message says it right below, and in a narrow
  split it left no room for the text.

Reason: two bars took a tenth of a small window's height and said less
than one.

### D613. A thread's split keeps the room's list beside its messages (proposed)

By D611, a list of threads would be gone from beside the messages as
soon as a thread was opened from it, in a window of common size: the
split halves the room, and half is too narrow for both. Going through a
room's threads one by one is what the list is for.

- **A new split for a thread** gives the room the width of its messages
  and its list, and the thread the rest, if a list stood beside the
  messages, half the room would not hold it, and the thread gets at
  least 320 px. Otherwise each gets half, as before.
- **Only a new split.** One that is there already keeps the widths the
  user gave it, and every split can be dragged as before.
- The rule is the core's (`kyubi_core::room_sidebar::thread_width`,
  RB-7); the widths are the shell's.

### D614. A thread's messages take reactions as the room's do (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for a thread view that is polished and can
be used with the mouse. Its messages showed no reactions and took none.
This supersedes the part of D303's last point that says so.

- **What is the same.** The reactions stand under a message, a press on
  one joins it or takes it back, pointing at one says who sent it, and
  `g +` shows the same in a card, as `g e` shows the message's emoji
  (D514). `+` opens the emoji picker, `1` to `9` toggle a reaction by
  its place, and the `kyubi` preset's `l`, `h` and `d` are the quick
  ones. The media viewer reacts to a thread's image as to a room's.
- **The buttons beside a message** come when it is pointed at or
  selected, as in the room. A thread's are the thumb and, on an image,
  *Save* (proposed): what is written in the panel answers the thread,
  and the menu has the rest.
- **`r` stays "write in the thread"** there, where the room's timeline
  has the emoji picker on it in the `kyubi` preset (proposed): the
  thread's key came first, and `+` picks in both.
- **The reaction goes through the thread's own timeline**, so it is
  looked up among the thread's messages and never among the room's, and
  where the account is only read there, it is refused as a thread's
  message is.
- **The panel's one question** covers it: before a reaction to a message
  that another account's keys decrypted (D46), and where
  `composer.confirm_send` asks. A reaction that comes while another send
  waits is refused, and that send stays (D70).

Reason: someone who reads a thread expects its messages to behave as
those of the room it hangs in.

### D615. A thread opens in the split that is there (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-25 that a thread open in an existing split
instead of a new one. Under D330 the first thread of each timeline made
a split of its own, whatever stood beside the timeline, so with two
rooms side by side, or after going on to the next room, a third column
appeared. This supersedes D330's first point ("The first thread splits,
always") and its third ("Where the split does not fit, a tab"); the rest
of D330 stands.

- **Only a centre that is not split is split.** The first thread from a
  timeline in the centre that has no thread place opens in another tab
  group of the centre, and in a new group to the right only when the
  timeline's group is the centre's only one.
- **Threads gather** (proposed). Of several other groups the thread goes
  to the most recently used one that holds a timeline's thread panel,
  not counting a thread that was kept or moved, and without one to the
  most recently used. A thread never opens over its own room, so two
  rooms side by side have their threads in each other's group. It is a
  tab after the active one there and in front of it, so a room that
  stood there is one press on its tab away.
- **The group becomes the thread place in the same edit**, as before, so
  the timeline's next thread takes the first one's place and one undo
  takes back both.
- **The next room goes on with the thread place** (proposed). A timeline
  previewed in place of another, from the navigator or by back and
  forward, takes over that room's thread place, and the thread panel in
  it is then the new room's: it stays on screen until the new room's
  first thread takes its place. A thread that was kept (`shift-p`) or
  moved stays, as with the same room's next thread.
- **`threads.open_in` stays as it is.** `split` means this rule, `tab`
  the tab beside the room. No setting brings D330's third column back.
- **The case without room is gone.** A new group is made only beside the
  centre's one group, where a split always fits.

Reason: a column for each room's threads leaves none of them wide enough
to read, and the user who made a split has said where the second thing
goes. What D330 guarded against, a thread that covers a conversation, is
what the owner asks for; the conversation keeps its tab. Without the
fourth point, someone who clicks from room to room would gather a thread
tab for each, which D200 rules out.

In the fourth point a "timeline" is a room's or a thread's, as the core
has one role for both: a thread that back leads to in the room's place
hands the thread place on to the room that comes after it.

Not chosen: a third value of `threads.open_in` for a split of its own,
which `ctrl-w` and a drag give already; and closing the last room's
thread when the next room is previewed, which takes away what may be
being read beside it.

### D620. An account's settings are sealed under the state key, and read before the account starts (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that nothing on the disk say in plain text
which accounts kyubi has. The registry was sealed already (D32), but an
account's own settings were a plain file beside a random `acct-id`, and
some of them say who the user is: a device name, a marker tag, an
identity server, command aliases.

- **The file** is `<data>/accounts/<acct-id>/settings.enc`, one document
  padded to a multiple of 4 KiB. No settings file of an account stands
  under `<config>` any more, and `<config>` keeps the application's, the
  profiles' and the policy's files, which D32 leaves plain.
- **The state key, not the account's store key** (**proposed**). Kyubi
  reads an account's settings before that account starts: whether it may
  connect without Tor or over IPv6 (`network.*`), whether it waits
  before it connects (`privacy.timing.within_profile`), whom it encrypts
  to. The account's store key is fetched by its actor, which is too
  late. The state key is there as soon as the registry is open, and
  nothing about an account is asked before that. What the choice gives
  up is erasing the settings of a removed account by deleting its key
  alone; the file is deleted with the account, as its registry entry is.
- **Bound to its account.** The `acct-id` is part of the sealed file's
  associated data, since all accounts share the key: one account's file
  put in another's place does not open.
- **Never looser than the file** (D147). Until the settings are opened,
  and where the file does not open, every setting of the account counts
  as its safest value, and changes are refused, since they would lose
  what the file holds. The file stays until the user discards it
  (`workspace::DiscardUnreadAccountSettings`), which sets it aside.
- **The old plain file** is sealed at the next start, both files are
  looked at again, and only then is the plain one deleted. One that does
  not parse stays where it is and counts as unread until it is repaired.
  Where a plain file stands beside a sealed one that says something
  else, nobody can say which is meant, so the account's settings count
  as unread, as two files of one scope do, until the user has the old
  one deleted.
- **Only for accounts the registry holds.** A folder of another account
  stays as it is, and the window says that it is there. It may be
  another computer's that shares `<config>`, whose settings would be
  lost there, or belong to a registry that did not open this time.
- **Removing an account deletes its settings** (**proposed**). The
  removal dialog offered to keep them, for the user to move to the
  account's next `acct-id`. A sealed file bound to the old one is of no
  use there, so the option is gone; D622 gives the user the text to copy
  before the removal.
- **What decides** which of the files counts, and when the plain one may
  go, is the core (`kyubi_core::sealed_settings`).

This supersedes the part of D32 that leaves an account's settings file
plain, and narrows R7 and D9 for accounts as D146 did for rooms: they
are edited in the app, or as text by D622.

Reason: the owner's requirement. A plain file in a folder named by a
random ID does not name the account, but its values can.

### D621. A sealed scope keeps its text as typed, and what identifies anyone apart from it (accepted as a feature; the form proposed)

The owner asked that comments and formatting survive when sealed
settings are edited as text (D622). So the text itself is what is
sealed.

- **An account's** `settings.enc` holds one text, in the format it was
  written in. A change made in the app edits that text as a file's is
  edited (D9), so it moves nothing else.
- **A room's or a space's** text is what stands between the braces of
  its table in `rooms.enc`, which stays the one JSONC text of D146. It
  is taken out and put back byte for byte, comments included, so those
  texts are always JSONC. A room's pinned space (`settings_parent`)
  stays in the table and is left out of the text.
- **What identifies someone is not in the text.** A setting's metadata
  says whether its value can say who the user is or name a room or a
  person (`identifies`). An account's such values are kept beside its
  text in the same sealed document. They are read by the same rules as
  if they stood in it, and only the app shows and changes them. A text
  that sets one is refused. An old file whose values cannot be taken out
  (one written twice, or behind a YAML alias) is sealed whole, so that
  no setting is lost; its text is then not given out.
- **Every setting has to say so.** A setting that takes free text and
  may be set on an account, a space or a room declares `identifies`,
  true or false; a test of the registry fails otherwise.
- **The room tables in an old account file** (from before D146) go into
  `rooms.enc`, under what is there already, key by key. Until that is
  built they apply from the account's sealed text.

Reason: a text shown outside kyubi would otherwise have to be searched
for names each time, and a room's comments would have no place.

### D622. Sealed settings can be edited in the user's editor, through a temporary file without names (accepted; the choices listed as proposed are proposed)

This answers [Q422](open-questions.md#for-the-user). The owner asked on
2026-12-23 for something like `git commit` without `-m`, and was told of
the plan below before it was built.

- **One scope at a time**: an account, a room or a space. The settings
  editor of that scope has a button, `settings::EditAsText`, which
  writes the scope's text to a file with a random name and opens it in
  the user's editor.
- **The file names nobody.** It says whether it is for an account, a
  room or a space, never which. The values of D621 are left out, and a
  comment at its top lists the ones that can only be changed in kyubi. A
  comment the user writes is shown again as it was typed.
- **Each save applies at once.** A save with a mistake changes nothing,
  and the settings editor says what is wrong and in which line, as for
  the other files kyubi watches. A change made in the app meanwhile is
  written to the file as soon as that holds no save kyubi has not taken.
  A save that comes first wins, since it is a whole text, and kyubi says
  that it replaced the change.
- **The end.** "Done", closing the settings editor, the account's stop
  and kyubi's end each take the last save and delete the file. "Done"
  with a mistake in the last save keeps the file, so that nothing typed
  is lost unasked; the other ends drop that save.
- **Where.** `<cache>/edit/`, which does not roam on Windows and is not
  the shared temporary directory, in a directory of this run with
  owner-only permissions. Kyubi holds a lock in it while it runs. At its
  start it deletes each such directory whose lock is free, so what a
  crash left goes with the next start.
- **What stays outside kyubi's reach**, and is said when it opens: the
  editor's own copies, such as backups, unsaved text and the list of
  recent files. They hold settings, not whose they are. While the file
  is open, programs running as the user can read it, as they can read
  kyubi's keys.
- **All rooms at once** would need their IDs in the text. Not built; a
  text view inside kyubi is the way if it is ever wanted.
- **What decides** what becomes of a save, and when the file may go, is
  the core (`kyubi_core::sealed_settings`).

Reason: the settings that D146 and D620 took out of reach of a text
editor stay editable in one. What is sensitive is mostly whose settings
they are, which the file does not say.

### D630. The SDK's databases are encrypted page by page (accepted; the choices listed as proposed are proposed)

matrix-sdk-sqlite encrypts values and leaves the rest of each database
readable: when every message was sent, when media was last looked at,
how many contacts, devices and rooms there are, how long each value is,
and the custom values kyubi does not seal itself
([the audit](plans/on-device-data-security.md#51-whether-audit-of-what-matrix-sdk-sqlite-0200-leaks-today)).
The owner agreed on 2026-12-23 to encrypt the whole files, and that this
means patching the SQLite library kyubi builds with.

- **The cipher.** SQLite is compiled from
  [SQLite3 Multiple Ciphers](https://github.com/utelle/SQLite3MultipleCiphers)
  2.8.0 (SQLite 3.54.1): every page of a database, its log and its
  rollback journal is sealed with ChaCha20-Poly1305, with a random nonce
  at each write. It needs no OpenSSL.
- **The patch.** `[patch.crates-io]` replaces `libsqlite3-sys` 0.39.1 in
  the root workspace by `crates/libsqlite3-sys`, a copy whose build
  script compiles the amalgamation that the `sqlite3mc-src` crate ships
  byte for byte as released (its SHA-256 was compared with the release's
  archive on 2026-12-23). `tor/` keeps its own SQLite (D5). matrix-sdk
  is not patched.
- **Temporary data stays in memory** (`SQLITE_TEMP_STORE=3`), and what
  is deleted is overwritten (`SQLITE_SECURE_DELETE`). The price:
  matrix-sdk compacts the media database after a clean-up, and SQLite
  then holds a whole copy of it in memory, up to the 400 MiB the SDK
  lets that database grow to.
- **The key** of an account's four databases is derived from its store
  key with BLAKE3 under a label of its own, and used as it is, with no
  passphrase stretching. Nothing new is stored in the keyring or in
  `keys.enc`.
- **matrix-sdk's own encryption of values stays on** *(proposed)*. It
  costs little, and a database whose pages were ever left unencrypted
  then still holds no message in clear.
- **A connection gets its key as it is opened**, in a function SQLite
  calls for every new connection in the process
  (`sqlite3_auto_extension`). It asks the core. A database inside an
  account's directories for which no key is known does not open, so a
  mistake cannot write one unencrypted without being noticed.
- **Existing databases are moved once**, when their account starts, each
  by itself and before matrix-sdk opens it. The database is copied into
  a new encrypted file beside it, the copy is read back and compared
  with the original, and only then renamed over it. Until the rename the
  old database is whole and is the one used, and from then on the new
  one, whatever moment kyubi or the machine stops at. The original must
  be open nowhere else, by another kyubi for example, and must have
  nothing left in its log. A copy left over from an interrupted move is
  never used; the next move starts again.
- **A database that could not be moved is used as it is** *(proposed)*,
  for example because the disk is full or another kyubi has it open, and
  the next start tries again. It is no worse protected than before,
  while a refusal would keep the user from their account. The log says
  so.
- **There is no setting to turn it off** *(proposed; the plan had one)*:
  nobody gains by a less private database, and turning it off would need
  a second move, back to files that tell more.

What stays visible: the number of accounts, and each file's size and
time of change. An encrypted database cannot be opened by an older
kyubi.

Reason: encrypting pages closes every such leak at once, those a later
matrix-sdk adds included. A fork of matrix-sdk-sqlite, a file system
layer of kyubi's own and SQLCipher with OpenSSL were weighed in
[the plan](plans/on-device-data-security.md#52-comparison-of-technical-approaches)
and rejected.

### D631. `kyubi-sqlite` gives databases their keys, and may use `unsafe` for it (accepted; details of D630)

The calls into SQLite that `rusqlite` does not wrap safely, registering
the function for new connections and handing over a raw key, are
`unsafe`. They live in one small crate, `kyubi-sqlite`, together with
the move of existing databases. D35 puts unsafe *operating-system* calls
into `kyubi-platform`; these are none, and `kyubi-platform`, which small
tools link too, would otherwise bring SQLite with it.

### D632. Kyubi's processes keep their memory to themselves (accepted; details of the at-rest plan)

In a release build `kyubi` and `kyubi-tor` ask the operating system, as
the first thing they do, to leave no copy of their memory on the disk
and to keep the user's other programs out of it
(`kyubi_platform::harden_process`). A development build does not, so
that a debugger reaches it. What was granted is logged; nothing that was
refused stops a start.

- **Windows.** The process's access list lets the user's other programs
  wait for it, see that it runs and end it, and nothing more. SYSTEM and
  Administrators keep full access. An entry for `OWNER RIGHTS` with
  `READ_CONTROL` alone takes back the owner's right to rewrite the list.
  KeePassXC gives itself nearly the same list by default (its
  `Bootstrap::createWindowsDACL`, read 2026-12-23). No Windows Error
  Reporting report is made for either program, and one made all the same
  leaves the heap out. A library from another machine, or one that a
  low-integrity program wrote, is not loaded.
- **Not on Windows:** the policies that keep every foreign library out
  (extension points, signed images, no generated code). They stop screen
  readers that load a library into the program they read, input methods
  and graphics drivers.
- **Linux.** No core dump: the limit is one byte, since the kernel
  ignores a limit of zero where a program such as systemd-coredump takes
  the dumps and gives up a dump whose limit is one (`fs/coredump.c`,
  read at v6.12). The limit passes to the programs Kyubi starts.
- **`kyubi-tor` alone is not dumpable on Linux** (superseded on
  2026-12-26 by D990: `kyubi` is not either). The plan wanted it for
  `kyubi` too. The desktop portal opens `/proc/<pid>/root` of its caller
  to tell a sandboxed program from others and refuses the call where it
  cannot (`open_flatpak_info`, xdg-desktop-portal 1.20.3), and nobody
  may open that of a process that is not dumpable (tried on Linux 6.18,
  2026-12-23). Kyubi would lose its file dialogs and the system's dark
  mode. For `kyubi` it is Yama's `ptrace_scope`, where the system sets
  it, that keeps other programs out.
- **macOS.** No core dump, and no debugger may attach.
- **`kyubi-tor` uses `kyubi-platform`** by path. It is the one crate
  both workspaces share; it depends on no other kyubi crate, so
  [D5](#decision-records) stands.

Reason: every other measure at rest ends where a crash report or another
program of the same user can read the keys from memory.

### D633. The data folders are the user's alone, and kyubi mends them (accepted; answers Q159; details of the at-rest plan)

At its start, before it opens anything in them but the empty file of the
lock on `<data>` (D790), kyubi looks at `<config>`, `<data>` and
`<cache>`: whose they are, and what others may do there. The core
decides (`folder_step`, ST-23).

- **Kyubi mends before it complains.** Until now the folders were made
  with the system's defaults, so on most machines the check of
  [privacy-and-security.md](privacy-and-security.md#file-permissions)
  would have refused every existing installation. A folder that others
  can reach is first made the user's alone, and looked at again.
- **A folder of another user is refused** (D825), and so is one that
  others can still write to after that: they could replace what kyubi
  reads. The user, SYSTEM or root, and Administrators count as the
  user's own side.
- **A folder that others can still only read is used**, and the log says
  so.
- **A drive that keeps no rights is used as it is**, such as a stick
  formatted as FAT, and the log says that too. Whoever has the stick can
  read and change what is on it, `<config>` with its network settings
  included, so it is as safe as the pocket it is in. Kyubi knows such a
  drive on Windows by what the volume says of itself, and elsewhere by a
  change of the mode that reports success and changes nothing; a
  question that fails counts as a drive that keeps rights.
- **On Windows the entries must pass on to new files**, and an entry for
  anyone else that lets them write counts as writing.

### D634. The passphrase can be chosen, changed and given up (accepted; details of D14 and D392)

- **It is done, not set.** "Protect Kyubi with a passphrase", "Change
  the passphrase" and "Keep the keys in the system's keyring" are
  actions. `privacy.at_rest.key_storage` says only what an installation
  without accounts begins with; one that has accounts goes by where its
  keys are, whatever the setting says (ST-24), so that editing it never
  shuts anyone out.
- **The keys stay the same keys.** The state key and the store keys move
  as they are. No database and no file is encrypted again, and a move
  cut short leaves one place that is complete.
- **To a passphrase.** The accounts end. Each session is sealed into its
  account's `session.enc`; then `keys.enc` is written in one step, and
  from there on it counts (ST-19). Kyubi starts again and asks for the
  passphrase. Only once it has opened the keys does kyubi delete them
  from the keyring, each one only where it is the same there and
  `keys.enc` holds it on the disk at that moment (ST-25).
- **To the keyring.** The keys are written there and read back; then
  `keys.enc` is renamed to `keys.enc.old`, and from there on the keyring
  counts. Each session moves to the keyring as its account next saves it
  (ST-9); until then `session.enc` opens with the account's key as
  before. Some keyrings forget at the end of a session
  ([Q690](open-questions.md#for-the-user)), which no reading back shows.
  So the old file stays for a week, and longer while the keyring does
  not hold the key that opens the list of accounts and one for each
  account on it (ST-30). What the old file itself holds cannot be asked
  without its passphrase. If a start finds it, and accounts, and a
  keyring that opens and does not hold their state key, it is put back
  and the passphrase asked for.
  **A keyring that does not open changes nothing**: accounts that were
  added since the move have their keys in the keyring alone, so going
  back to the file for one bad start would shut them out. The window
  says what is wrong, and lets the user go back to the file if the
  keyring is gone for good
  (*since 2026-12-25; before, they had to rename it by hand*). Only once
  the earlier passphrase has opened the file does it take the key file's
  name, since from then on nothing else opens the accounts. The
  keyring's copies of its keys go as after any move, if it ever opens
  again; the key of an account that was added since stays there. A
  keyring that opens and does not answer, a locked one for example,
  counts as one that does not open here. The file is no more than the
  disk held all the time. The move is refused where the keyring holds
  another state key.
- **After a second move to a passphrase** the first one's file may open
  with a passphrase that was given up. It goes at the first start in
  which the new `keys.enc` has opened and holds every key on the disk,
  however old it is, and every start asks. One that stays because a key
  is missing is not written over by a later move.
- **A question without an answer is no answer.** A keyring that fails,
  or a file that cannot be read, never counts as "the key is not there":
  copies in the keyring are owed on until it has said of each key that
  it is gone or another's, and a start that cannot tell whose the shared
  state key is stops. Before a copy is deleted the disk is told to keep
  the name of the file that stands for it, so that a power cut does not
  take both.
- **A command that only reads changes none of this.** `kyubi logs` may
  run beside the app: it takes no key over and moves no file.
- **Each installation has a state key of its own in the keyring.** Until
  now one under `--data-root` shared the entry `app/state-key` with the
  one in the system's place, so that deleting it for one shut the other
  out. An installation under `--data-root` now keeps its key under
  `app/state-key-<id>`, the random id in `<data>/keyring-id`; at its
  first start with this it takes the shared key over. One that is not
  started before the other moves to a passphrase still loses its list of
  accounts.
- **Key files.** A passphrase can be joined by files that must be there
  too: up to the first MiB of each, hashed, the hashes sorted and given
  to Argon2id as its secret input. `keys.enc` does not say whether there
  are any, and the window's text after a failure names both.
- **Wrong tries wait.** From the fourth in a row on, 1, 2, 4, 8, 16 and
  then 30 seconds (ST-26). It slows a person at the keyboard, not a copy
  of the file: Argon2id does that.
- **A forgotten passphrase** cannot be recovered. "Start over" in the
  window moves the locked accounts into a folder of their own beside the
  data and begins anew. Nothing is deleted, so a passphrase remembered
  later still opens them by hand; the window names the folder.
- **Every move happens at a start.** The keys move while no account runs
  and no database is open. So each of the actions ends kyubi in order
  and starts it again with `--start-again <why>`, and the window that
  comes before the main one asks what it needs. The new process waits
  for the old one to be gone: its standard input is a pipe that only the
  old one holds. The option is kyubi's own and is not listed.

### D635. Log files are one encrypted stream a run (accepted; details of D74)

- **One file for each run**, `<cache>/logs/<start in UTC>.kylog`, and
  not one for each account as D74's design had it: an outline is read in
  the order things happened, across accounts, and each record names its
  account's `acct-id`. A file for each account would also tell how many
  there are.
- **The format is `KYL1`**
  ([the plan, 6.1](plans/on-device-data-security.md#61-on-disk-log-format-kyl1-framed-aead-stream)):
  a header, then frames, each sealed for itself and numbered, and a last
  one that says that the file was closed. A file cut short is read up to
  the cut. Anything else that does not fit is refused (LE, component
  137).
- **What a file is, the core says from its first bytes:** a log of this
  version, one kyubi does not know, or plain text.
- **Records from before the keys are open** wait in memory and are
  written once they are. Without the key nothing is written.
- **A development build on a made-up root** writes plain lines, as D74
  has it for the harness, unless its keys come from a real store.
- **Writing.** A thread of its own writes what came in, about every
  second. A file ends at 8 MiB and another begins; the newest ten are
  kept.
- **Reading.** `kyubi logs <file>` opens the keys as kyubi does: from
  the keyring without a question, or with the passphrase, asked for on
  the terminal without showing it or read from the file descriptor
  `--passphrase-fd` names, never from an argument. `kyubi logs` without
  a file lists the files there are. Plain JSON lines are still read.
- **Any command that needs the keys opens them the same way**
  (`authenticate`), `kyubi config` among them.

### D636. A lock ends the process, and needs a passphrase (accepted; details of the at-rest plan)

- **Locking is quitting and starting again at the passphrase window.**
  The windows close at once, the accounts end in order, and the process
  ends with everything it had in memory; a new one asks for the
  passphrase and, once it has it, puts the windows back as at any start.
  Wiping a running client instead would mean every buffer of matrix-sdk,
  SQLite, GPUI and the graphics driver, which kyubi cannot reach.
- **Without a passphrase there is no lock.** The keyring would open
  again without a question, so a lock would only look like one. The
  action says so and offers to set a passphrase.
- **What locks** is the core's answer (LK, component 136): the action
  `app::Lock`; and, each by a setting, no key, click or pointer movement
  in a kyubi window for `privacy.at_rest.auto_lock_minutes`; the
  system's own lock (`privacy.at_rest.lock_on_screen_lock`); and the
  machine going to sleep (`privacy.at_rest.lock_on_sleep`).
- **A locked kyubi receives nothing:** no messages and no notifications.
  So only sleep locks by default, where nothing arrives anyway; the
  other two are off until chosen
  ([Q921](open-questions.md#for-the-user)).
- **Sleep does not wait for long.** Windows gives a program about two
  seconds. Where the accounts take longer to end, the rest happens after
  the machine wakes, and a hibernation file may hold what was in memory.
- **What each system reports.** Windows: the session's lock
  (`WM_WTSSESSION_CHANGE`) and the suspend (`PBT_APMSUSPEND`). macOS:
  the screen's lock (`com.apple.screenIsLocked`, which Apple does not
  document) and `NSWorkspaceWillSleepNotification`. Linux and FreeBSD:
  logind's `Lock` for the session and `PrepareForSleep`, the second held
  back with a delay lock until kyubi is gone. A desktop that locks its
  screen without telling logind goes unnoticed. The event
  `session.watch` says what kyubi hears of.
- **The window can be gone for some seconds.** With several profiles the
  accounts take their ordinary time to end (D134), up to ten seconds,
  before the passphrase window comes.

### D637. No picture is written to a file on its way through kyubi (accepted; supersedes D52)

The owner asked on 2026-12-23 that nothing of a picture or a preview be
on disk unencrypted
([kyubi's own caches](privacy-and-security.md#kyubis-own-caches)).

- **ffmpeg reads a HEIC or AVIF picture from its standard input**, as
  D51 had it, with `-protocol_whitelist pipe`. It cannot read a tiled
  HEIC that way
  ([Q126](open-questions.md#settled-by-a-test-or-prototype)), so the
  pictures of an iPhone fail there and are offered as plain files, as
  they are without ffmpeg. No build gave the step an ffmpeg so far, so
  nobody loses anything. A decoder kyubi brings itself can take them
  from memory; it comes with playing videos.
- **What arrives is kept in one place**, matrix-sdk's media store, whose
  values and pages are both encrypted (D630). Kyubi keeps no other cache
  of pictures, gives none to the system, and does not call matrix-sdk's
  `get_media_file`, which writes the decrypted file to a temporary
  directory: `clippy.toml` refuses it.
- **Every place that writes a file is known by name.** `kyubi-e2e`'s
  `inventory` lists the source files that write files, with what each
  writes, and fails on one that is not listed. `kyubi-matrix`'s
  `media_on_disk` has an account receive a picture in every format kyubi
  shows, in a row, in the viewer, as an avatar and to be saved, and then
  searches its folders and the temporary directory for the file and its
  pixels.
- **What the user saves is in the clear**, where they chose (D300).

Reason: a temporary file is only deleted, not wiped, and is found again
on a disk that is taken out.

### D638. What may be done with a received file needs a permit of the core (accepted)

The disk half of [D841](#decision-records)'s rules is held by the core,
as that record asks.

- **Four uses exist**: keeping a file in the account's encrypted store,
  saving it where the user chose, opening it in another program, and
  sending it on. `kyubi_core::received::file_permit` gives a
  `FilePermit` for one use of one file of one account, or the reason
  against it ([component 97](verification.md#97-received-files), RF-12
  to RF-17). A file must be whole, and an encrypted one must have the
  hash its event gives. There is no use for a temporary file, another
  cache, the clipboard or a notification.
- **`kyubi-matrix`'s `account/received.rs` is where received bytes come
  in**, as a `Body` that says what is known of them, and the one place
  that reads and writes the media store. `ReceivedFile::save` is the one
  place that writes them in the clear. `kyubi-e2e`'s `inventory` finds
  another caller of either.
- **matrix-sdk keeps nothing kyubi fetches.** It did so for avatars.
- **The store proves nothing.** An encrypted file read from it is
  compared with its hash each time, also to be shown, and is taken out
  if it does not have it.
- **No event may name the place of another file.** Kyubi keeps an
  encrypted file under an address of its own making, at a server that
  cannot exist. An event that gives such an address gets nothing, from
  the store or from the fetcher ([B889](bug-ledger.md)).
- **A file that was changed on its way is said to be that**, where the
  user saves or forwards it, and no longer "could not be fetched".

Reason: that every fetch checks the hash and every store is encrypted
was true of the code as it stood, and nothing kept the next change from
undoing it.

### D639. Kyubi's own keys lie in locked memory, and it runs without where the system refuses (accepted)

- **What.** The keys kyubi keeps while it runs are
  `kyubi_platform::secret_mem::SecretKey`s: 32 bytes in a page that is
  locked in memory, left out of dumps and wiped in a child process, as
  far as each system has that
  ([Keys in memory](privacy-and-security.md#keys-in-memory)).
- **Keys share pages**, 16 KiB of them at first, enough for some eighty
  accounts, and none is given back. A process may lock little memory: 64
  KiB on Linux before 5.16, and part of the working set on Windows. One
  page for each key would use that up with a few accounts.
- **No guard pages** around them, and no page that is made readable only
  while a key is used, which the plan had. They guard against a stray
  read or write in the same process, which safe Rust doesn't make, and
  each would cost two more pages or two system calls for each use.
- **A refusal stops nothing.** The key is kept in ordinary memory and
  the log says so once (`keys.not_locked`). To refuse the start would
  keep the user from their messages for a small risk.
- **Not built:** `memfd_secret`, which would keep the computer from
  hibernating while kyubi runs.

Reason: a page file can keep a key for months after kyubi has ended, and
a store key opens everything an account has on the disk. The gain is
small where the disk or the page file is encrypted.

### D640. The emoji setting is applied where GPUI lays out text, so it holds in input fields too (accepted)

The owner reported on 2026-12-23 that the composer draws the system's
emoji, without flags on Windows, whatever `appearance.emoji` says. D133
left the input fields out, because kyubi does not lay them out. This
replaces the last sentence of its "Where it applies"; the rest of D133
stands.

- **Why not in the field.** The inputs of gpui-base 1.0.0, and of 1.1.0,
  shape their text in one font. A decoration can change a range's colour
  and weight, not its family. A font's fallbacks don't help on Windows:
  GPUI hands them to DirectWrite, which looks for them among the
  system's fonts and not among the bundled ones.
- **Below GPUI's layout.** `kyubi_ui::platform` wraps the platform given
  to GPUI and changes one thing, its text system. A view marks its font
  with `emoji_faces()`, and everything inside inherits the mark. When a
  line in a marked font is laid out, the wrapper cuts it into the core's
  emoji runs (component 50) and has each drawn in its face. The width
  that GPUI gets back is the true one, so the caret, the selection, a
  press of the mouse and the wrap all fit what is drawn.
- **The mark is a font fallback's name** that names the setting. GPUI
  keeps a laid-out line by its font, so another setting is another font,
  and every line is laid out anew. The mark never reaches the platform.
- **Where.** The windows' root, what is dragged, the staged files and
  the switcher. The field of the passphrase that unlocks kyubi shows no
  letters and is left out.
- **Text of kyubi's own elements** still gets its faces from
  `emoji::text`, which also knows a reaction key from a text.

Reason: one place serves every field, present and future, and the rule
stays the core's. The other ways were a patched copy of gpui-base, which
would have to follow each of its releases, and an editor of kyubi's own.

### D641. On Windows emoji are drawn four times larger and averaged (accepted)

The owner reported on 2026-12-23 that small emoji have coloured edges
and asked whether the flattened fonts of [D212](#decision-records) cause
them. They do not (B640). A COLRv0 glyph is a stack of flat shapes. The
platform smooths the edge of each by itself and lays it over the one
below, so where two shapes end at the same edge, the lower one shows
through in every pixel of it. That is so in all four fonts.

- **The way.** The text system of [D640](#decision-records) asks the
  platform for the glyph at four times the size and averages each block
  of 16 pixels, colours weighed by their opacity. GPUI keeps the result
  in its atlas, so each glyph is drawn once for each size.

- **Measured** on 2026-12-23 over every colour glyph of the four fonts
  at 28 pixels, drawn with FreeType and compared with a drawing 16 times
  larger. Pixels of an emoji that are off by more than 16 of 255, on
  average:

  | Set | At its size | At 4 times |
  |---|---|---|
  | Twemoji | 17.7 | 0.03 |
  | OpenMoji | 30.9 | 0.09 |
  | Noto | 31.2 | 0.21 |
  | Blobmoji | 21.9 | 0.20 |

  DirectWrite itself, on a CI runner the same day, over every seventh
  glyph: 57 to 66 pixels of an emoji were off by more than 24 before,
  and 0.01 to 0.24 are now.

  At 3 times, 0.6 to 2.2 pixels stay off. Google's own drawings of 13
  Noto emoji, with their gradients, come out as far off as the flattened
  font when a renderer blends them shape by shape.

- **Only where kyubi draws the bundled faces** (D133), so on Windows,
  and there for Segoe UI Emoji too, whose glyphs are layers as well.

- **The cost**, once for each glyph and size: 0.3 to 0.7 ms in an
  optimised build on that runner, where it was 0.1 to 0.5 ms.

Reason: it needs no change to the fonts, and holds for any that follow.
Cutting the hidden part out of each lower shape would leave a gap of the
background's colour along the same edges.

### D642. Settings that choose among named sets list them by name (accepted)

The owner asked on 2026-12-23 for `appearance.emoji` in alphabetical
order, in place of the order in which the sets were built.

- **`appearance.emoji`** lists `system` first, since it is no set, then
  the sets by the name shown.
- **`keymap.preset`** lists `kyubi`, its default, first and then the
  others by name.
- **Choices with an order of their own** keep it: from little to much,
  from safe to less safe, or by time.

Reason: a name is what a reader looks for in such a list.
`named_sets_are_listed_by_name` in `kyubi-settings` checks both.

### D650. A feature's switch turns all of it off, or the feature has none (accepted)

The owner found on 2026-12-23 that `features.spaces` set to off changed
nothing in the navigator, and asked for one of two things: that a core
feature is no "feature" at all, or that its switch really disables it.
Both hold now, each where it fits.

- **A module has a switch only if Kyubi is whole without it.** Spaces
  has none: the navigator's tabs, a space's settings (D145, D450) and a
  room's home space rest on spaces, and a switch for the browser alone
  promised more than it did. A value left under `features.spaces` in a
  settings file is an unknown key: it draws a warning and changes
  nothing, and the file counts as read (D147).
- **Where a switch is off, nothing of the feature is offered, sent or
  asked for**, at once, or its description says when.
- **What others sent never vanishes for it.** It keeps one plain row
  that says what it is and that the feature is off here, whatever
  `timeline.unsupported_events` says: `hide` is for events Kyubi does
  not know.
- **A switch can be set no more narrowly than its off can be kept.** The
  switches of threads and of reporting go no narrower than an account
  now: whether replies are hidden is one answer for an account, and
  reports are offered from places that are no room. A value set for one
  room or space no longer counts. Q151's answer stands: reporting keeps
  an ordinary switch.
- **A switch's description says what off means.**

The full rule for a new module, and what off means for each of today's,
is in [features-and-mscs.md](features-and-mscs.md#flag-tier). Its
decisions are the core's `kyubi_core::switch`
([verification.md §133](verification.md#133-what-a-feature-switch-turns-off)).

Reason: a switch that leaves half a feature in place is worse than none,
since whoever sets it believes something is off that is not. A message
that disappears without a word is worse still, because the reader cannot
know to ask about it.

### D660. The settings are the window's, with a tab for each account of its profile (accepted; the choices listed as proposed are proposed)

The owner noted on 2026-12-23 that an editor headed with one account's
name misleads: accounts share their profile's settings, and profiles
share those of all profiles, so two of its three tabs were not about
that account at all. They asked for settings that belong to no account,
with a tab for each account of the profile in place of "This account",
and for the panel's tab to carry no account's avatar. This replaces, for
settings, the first sentence of D150's "an editor opens on the profile"
as built, by which the focused panel's account chose the editor (D11).
D150's other rules stand.

- **One editor for the window.** It is called "Settings" whatever has
  the focus. Its scope tabs are "All profiles", "Profile: " with the
  profile's name, and one for each account signed in to the profile, in
  the rail's order. Each profile has a workspace of its own (D240), so
  its settings never show another profile's accounts. The editor of one
  room or space (D146) stays apart and is named for its room and
  account.
- **What a tab lists.** An account's tab shows the values that account
  uses. The other two show what holds where no account differs, and a
  row there names each account of the profile whose own value is used
  instead ("Overridden by"), or that sets one where the tab's file has
  none ("Also set for"). Any other account, of another profile or
  removed with its settings kept, is only "an account outside this
  profile": neither which nor how many is said, since profiles keep
  accounts apart (D134).
- **An account is drawn by its avatar and its user ID**, as in the
  titles of its other panels, and named by its label to a screen reader.
  A display name would not do: two accounts may share one.
- **Many accounts, or a narrow panel.** The tabs go on in further lines,
  so that every account is in sight, and past four lines they scroll
  with the tab shown in view (**proposed**).
- **Straight to an account.** `account::OpenSettings` opens the settings
  on one account's tab: "Settings" in the account's menu, `space o c`,
  and an entry for each account in the palette. "Why?" beside a
  notification leads to the tab of the account it is about.
  `workspace::OpenSettings` opens them on the profile's, or leaves the
  tab they show (**proposed**).
- **A change goes to the tab it was made on, or nowhere.** Another tab
  closes the open field or list, as D150 has it for another setting.
  When the account of the tab shown is signed out or moved to another
  profile, its tab goes and no other takes its place: the editor lists
  nothing and asks for another tab, so that what is still typed for the
  account is not taken for the profile. A removal takes the tab when it
  closes the account's panels, before it deletes the settings, and a
  removal that fails gives it back.
- **The panel's tab has the settings icon** and no other mark: no
  avatar, no account's badge and no account's colour, whichever scope
  tab is shown.
- **Automation.** `settings_editor::SetTarget` takes the account by its
  place on the rail, and needs it where there are several. A snapshot
  calls an account `acct:<n>`, never by its `acct-id`.
- **A saved layout** with an account's editor from before opens the
  window's settings instead, once.

Which file a change is written to is still the core's (D150, SE-7), and
so is which tab follows another. No new rule needed a proof.

Reason: the owner's request. A tab for each account says whom a change
applies to in the place where it is chosen, and nothing in the heading
can contradict it.

### D661. The settings' list of sections follows the scrolling (accepted; how the last sections are marked is proposed)

The owner asked on 2026-12-23 that the list of sections beside the
settings follow the settings as they are scrolled. Until then it marked
the selected setting's section only.

- **The last thing done decides.** A scroll by the wheel or the scroll
  bar marks the section in view. A move by key, a press on a setting or
  a section, and a search mark the selected setting's, at once and
  without passing the sections between.
- **The section in view** is the one at the top edge of the list. Over
  the last screenful that line moves down to the bottom edge
  (**proposed**), since the sections there are too short to reach the
  top: each is marked on the way and the last one at the end. In a list
  too short to scroll the selected setting's section stays marked.
- **The marked entry stays in sight**: the list of sections scrolls to
  it when it is another than before.
- **The selected setting stays selected** through a scroll, as it was. A
  step to the next section goes on from the marked one, and a step to
  the next setting from the selected one.

Where a heading lies against the line is pixel geometry and stays in the
shell (EX-1).

### D670. A long message can go as a file (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that a message that is too long be sent as
a Markdown file: by itself, after a question, or not at all, as a
setting says; as another kind of file where that is wanted; and on
request, with a command that has flags. The question can remember its
answer: *as a file* turns the setting to `automatic`, *as a message*
turns it to `off`. Until then a message past Matrix's size limit was put
in the queue all the same, and the server refused it there.

- **Two limits.** The *comfort limit* is the user's: more than 4,000
  characters or more than 100 lines (**proposed**), each settable, and 0
  for none. The *hard limit* is Matrix's: a whole event has at most
  65,536 bytes
  ([specification, Size limits](https://github.com/matrix-org/matrix-spec/blob/main/content/client-server-api/_index.md#size-limits),
  read 2026-12-23), counted with what the server adds and, in an
  encrypted room, after base64. Kyubi counts the content it would really
  send, formatting, mentions and reply included, and keeps room for the
  rest. A room whose encryption is not known counts as encrypted.
- **What the setting does.** `composer.long_messages.send_as_file` is
  `automatic`, `ask` (the default) or `off`. Past the comfort limit
  `automatic` sends the file, `ask` asks, and `off` sends the message.
  Past the hard limit no message can go, so `off` asks too, with the
  file and going back to the text as the only answers. A value that
  cannot be read asks.
- **What a file would lose is asked about** (**proposed**). A file
  cannot hide a spoiler, and is no emote and no notice. Such a message
  never becomes a file by itself: the question says what would be lost.
- **The question** names what it is about (the characters and lines, or
  that it is too long for a message) and has three answers:
  *Send as a file*, *Send as a message*, and *Cancel*, which keeps the
  text and changes nothing. *Remember my choice* is off at first, and
  says which setting it changes and for which scope. Past the hard limit
  it remembers only the file, since going back to the text says nothing
  about other messages.
- **Where the choice is kept** (**proposed**). Where the value that
  holds now comes from: the profile when it is the default, all
  profiles' or the profile's, the account when it is the account's, and
  the room when a space, the room's plain value or a condition of a
  wider scope says it. Where the room's plain value would not win
  either, against a condition of the room's own table, the session or a
  policy file, and where the setting could not be read, the question has
  no *Remember my choice* ([Q960](open-questions.md#for-the-user)).
- **The length is asked about first,** then the sending account
  (`composer.confirm_send`), so that nobody confirms a send that then
  asks what to send.
- **The file.** `message.md`, declared `text/markdown`, where the text
  was read as Markdown, and `message.txt`, `text/plain`, where it was
  not, or where `composer.long_messages.file_type` is `text`. It holds
  the text as typed, in UTF-8. The name is the same for everyone and
  says nothing about the user. It is made in memory and goes the way
  every attachment goes: read-only rooms, the permit, the encryption of
  an encrypted room and the send queue. Kyubi writes no copy to the
  disk; the send queue's store keeps it encrypted until it is sent, as
  it keeps every message.
- **Nothing gets lost around it.** The file answers the message the text
  would have answered and goes into the same thread. Its caption is the
  beginning of the first line, without the marks of a heading, at most
  100 characters, and the people mentioned after that; `m.mentions`
  names everyone the text mentions, so they are notified as by a
  message. The caption of a text that hides something is left out, but
  for the reason a `/spoiler` gives, which is there to be read first.
- **`/paste [--as <extension>] [--caption <text>] [text]`** sends a file
  whatever the setting and the length. `--as` takes `md`, `txt` or any
  other extension of up to 8 letters and digits, such as `rs` or `log`;
  anything but `md` is declared `text/plain`. Without text it puts the
  clipboard's behind the command, through the same check as every paste
  (D351), so that it is seen before it is sent (**proposed**). Where the
  composer holds a draft or an edit, it is refused.
- **Editing.** An edit stays a message, whatever its length, since an
  edit cannot turn a message into a file. An edit carries its content
  twice; one past the hard limit is refused with that reason, and the
  text stays.
- **Several rooms** (**proposed**). The comfort limit is not applied. A
  message past the hard limit in any of the rooms is refused before the
  first one is sent, and the reason names the way that works: attach a
  file and choose *Send to several rooms…* (D232).
- **Egress (D16).** No new host and no new content: the text goes to the
  same server and the same room. In a room without encryption the server
  now keeps it as a media file too, which deleting the message need not
  delete.

The core decides (`kyubi_core::long_message`,
[verification.md §135](verification.md#135-long-messages)); the shell
measures the text, asks, and builds the event.

Reason: the owner's request. A long log or listing pushes everything
else out of a room's timeline, and one past the hard limit could not be
sent at all. The question by default keeps a change of form from
happening unseen.

### D680. Work that goes on by itself is listed in one view (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the
[background tasks view](plans/background-tasks-view.md) in the bottom
dock, with a button in the status bar: first for the commands that act
on many people or rooms, with pause, resume and cancel, then for images
that load slowly, and later for large downloads. This record, D681 and
D682 replace the plan where they differ from it.

- **One list for each profile.** The view `Tasks`, titled "Background
  tasks", belongs to the profile's workspace (D240), so it can hold
  nothing of another profile. It is a tab of the bottom dock.
- **What is listed at once**: work on more than one person, room or
  setting. That is inviting, removing, banning and changing roles,
  joining, leaving, renaming, a message to several rooms, and saving
  several settings of a room.
- **What is listed only once it is slow** (**proposed**): work the user
  waits for anyway, such as an image that loads, a file that is fetched
  to be saved, or an act on one person. It stands in the list after five
  seconds and goes when it ends, but never sooner than two seconds after
  it came, so that nothing flashes past. The images that load in one
  room are one line.
- **What a line says**: the account, what is done, how many are done,
  not done and left, and why it waits. A line of several people or rooms
  unfolds into one line for each, with what came of it.
- **What has ended stays** until the user clears it, fifty at most, the
  oldest going first (**proposed**). It is in memory only. A task that
  was cut off (D682) is not among the fifty: it stays until it is gone
  on with or cleared.
- **The button** is a toggle, as the inbox's and the log's are (D436).
  It counts what goes on, and says when something ended with a part not
  done or that it was cut off, until the view has been on screen. A task
  the user cancelled is not counted: they were there.
- **Nothing is said of progress to a screen reader.** The end of a
  listed task is said once, politely, except that something the user
  only waited for, such as an image, says nothing when all is well
  (**proposed**, [Q970](open-questions.md#for-the-user)). The number
  done is in the line for whoever goes there.
- **What the server or the SDK does not tell is not made up.** An image
  or a download has no percentage, since matrix-sdk 0.20.1 gives the
  bytes of a download only when all are there. Such a line shows how
  long it has gone on.
- **In logs and snapshots** a task is its number, its kind and its
  counts, never whom or what it is about (D22, D54).

Reason: the owner's request. Bulk commands showed how far they were only
in the panel they were typed in, which had to stay open.

### D681. A bulk command can be paused and cancelled between two requests (accepted; the choices listed as proposed are proposed)

- **Between two requests.** Each person, room or setting is one step,
  sent once and answered before the next. Pausing and cancelling take
  effect there. The request on its way is not taken back, since the
  server may have done it: until its answer is in, the view says that
  the task pauses, and only then that it is paused.
- **What is done stays done.** Cancelling undoes nothing. The view says
  so where it offers it, and shows how many were done, not done and not
  begun, and whose outcome is not known. An invitation that shares a
  room's history is several requests that the SDK sends by itself; three
  seconds after a cancel it is given up, and its outcome is then not
  known.
- **What a person agreed to is judged again after a pause**, like after
  a pause of the server's (D470): the room may have changed meanwhile.
  The list never grows. A leave is judged by whether the account is
  still in the room; what its question warned of is not compared again
  (**proposed**). A file that is fetched to be saved can be cancelled
  but not paused, and images that load can be neither.
- **When the homeserver asks for a pause**, the task waits as long as it
  asks, and the view counts down. Where the server names no time it is
  five seconds. A step that was put off again after five such pauses, or
  for longer than an hour, counts as not done, and the next one still
  waits, an hour at most (**proposed**; until now a pause of more than a
  minute gave the step up and the next was sent at once). The pause
  holds for all bulk work of that account, and resuming a paused task
  does not cut it short.
- **One bulk request at a time for an account.** Two bulk commands of
  one account take turns, step by step: what a step reads and what it
  then sends share one turn, so neither command writes over what the
  other wrote in between. Two accounts do not wait for each other. A
  paused task holds up nothing, except that a paused message to several
  rooms is still the profile's one (D132).
- **The question goes, the work stays.** The question that was agreed to
  shows the progress as before. It can be sent to the background, and
  closing its panel or starting another command does that by itself.
  Until now closing the panel stopped a command on rooms and not one on
  people.
- **A message to several rooms** keeps its own queue (D132, component
  49) and its rules for a room's queue (D231, D234). It is paused there:
  accounts finish the sends on their way and begin no other. A pause
  does not stop the send queues, so ordinary messages go on. Only
  what failed is offered to be sent again there, never a message
  that may still go out by itself (D231).
- **Trying again** asks again about those that were not done, in the
  same question the command first had. What the rules refused is left
  out. A step that turns out to need a question of its own, because the
  room changed meanwhile, is not done, and trying again asks that
  question.

Reason: honest controls. A cancel that claimed to stop what the server
has already been asked for would be believed.

### D682. A bulk command that was cut off is offered again, never continued by itself (accepted; the choices listed as proposed are proposed)

- **Cut off at once.** An account that stops, for "Require Tor", a
  pause, a sign-out or its removal, ends its tasks there and then
  (D233). What was not begun is not done, what was on its way is not
  known, and the task says that it was cut off. Nothing of it is sent
  when the account starts again. A message to several rooms goes on for
  its other accounts.
- **After a restart** (**proposed**) the view lists the commands on more
  than one person or room that had not ended, paused ones too, as cut
  off. "Go on" asks about those left in the command's own question,
  which reads their rooms afresh. Only the answer to that question sends
  anything.
- **Where it is kept.** In the profile's entry of the sealed session
  file (D110), with the rooms, the people and the reason, until it is
  gone on with or cleared. A removed account's are deleted with it. What
  has ended is not kept.
- **A message to several rooms is not kept** (D132): which rooms it was
  for would link the accounts it goes through.

Reason: hours may lie between the two, in which a room, the user's role
or their mind has changed. A ban that goes out at a start, unasked, is
worse than one that has to be asked for again.

### D690. A replied-to message that is not loaded is looked for (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that Kyubi try harder to avoid "A message
that is not loaded" over a reply. Until this record the quote over a
reply was filled from the messages its own panel had loaded and from
nowhere else: matrix-sdk-ui leaves the rest to
`Timeline::fetch_details_for_event`, which nothing called. The same
words also stood over a deleted message, one that could not be
decrypted, and a poll, all of which were loaded.

- **Where it is looked for.** Among the panel's loaded messages; then in
  the messages the account keeps on this device, which asks nobody; then
  at the account's own homeserver
  (`GET /rooms/{roomId}/event/{eventId}`).
- **The homeserver is asked only for what is on screen** (**proposed**):
  for a reply that a list has drawn in its view, or the message that the
  draft of a composer on screen answers. Opening a room therefore asks
  for the few replies one sees, and scrolling past asks for no more. The
  request takes its account's turn in the queue of D332, and an account
  has one such request on its way at a time.
- **A profile that the window does not show asks for nothing**, nor does
  what waited for its turn there, so that no two profiles ask at the
  same moment for a message of a room that both are in (D134).
- **Once.** What came of it holds for every panel of the account, and is
  kept in memory until the account stops. A request that failed is made
  again when the user presses *Try again*, and once after each return of
  the account online, when the reply is on screen (**proposed**). One
  that the homeserver refused, since the message does not exist or the
  account may not see it, is not made again, unless the account's list
  of ignored people changes, since a homeserver may refuse the message
  of an ignored person.
- **What is found is treated as any other message.** It is decrypted
  with the account's own keys, and again when a missing key arrives: a
  third sanctioned use of `Room::decrypt_event`, in `key_pool.rs` and
  with no permit, since only the account's own client is asked (compare
  D114). One that the account cannot decrypt is offered to the key pool
  (D46) as a row of a timeline is, and the pool's text is marked as the
  pool's. The text of a spoiler is not shown (B441). The newest valid
  edit stands (MS-9). Requests go through the account's own client, on
  its route, and end with it under "require Tor" (D322).
- **What happens to it later.** When the homeserver reports that it was
  deleted, the text goes at once, and an answer that was already on its
  way does not bring it back. A valid edit replaces the text.
- **Not matrix-sdk-ui's own way.** `fetch_details_for_event` (0.20.1)
  works for one timeline at a time, leaves a sticker that is a reply
  "pending" for ever, shows the message of an ignored person, does not
  say why a request failed in a form it keeps, and learns of no later
  deletion or key.
- **The core decides** (`kyubi_core::replied`,
  [verification.md §139](verification.md#139-the-message-a-reply-answers)):
  when a homeserver is asked, for which rows, what an answer changes,
  and what the quote shows.

What it tells the homeserver: that a reply to this message was on screen
at about that time, which loading pages of messages does not say. No
other host is asked and no other member learns of it. Whether that wants
a setting is [Q980](open-questions.md#for-the-user).

Reason: a reply without what it answers often cannot be understood, and
the message is nearly always one request away.

### D691. A quote says why it shows no text (accepted as a feature; the words are proposed)

| What came of it | The quote over the reply |
|---|---|
| Still looking, or not asked for yet | "Loading the message…" |
| Found | The sender and the text on one line; for a poll its question; for a message without text what it is, such as "A shared location" |
| Deleted | "This message was deleted" |
| Found, and no account may show its text | The sender, and "This message can't be decrypted" |
| From somebody the account ignores | "A message from someone you ignore", without the name |
| Refused by the homeserver | "This message does not exist, or this account may not see it" |
| Failed | "The message could not be loaded", and a *Try again* button |

*Try again* is `timeline::LoadReplied`, with a key, a palette entry and
a menu entry. It is there only after a failure. The quotes in timeline,
thread and event panels are the same. Search results and the pinned list
show no quotes.

Being deleted wins over everything else, and being ignored over all but
that, so that neither a kept text nor another account's keys show what
should not be shown.

Reason: "not loaded" sounds like a fault that waiting will mend, and was
said of messages that no waiting brings back.

### D692. A stored draft answers its message as soon as that is found (accepted as a feature; the choices listed as proposed are proposed)

[D412](#decision-records) kept a stored draft's reply target until the
room's timeline had loaded the message, and refused to send until then,
which for an old message meant until somebody scrolled there. The rest
of D412 stands.

- **The message is looked for as in D690**, and the composer shows its
  sender as soon as it is found. The draft can then be sent as the reply
  it is, though the timeline has not loaded the message.
- **The reply is made from what is held of the message.** matrix-sdk's
  own `Timeline::send_reply` (0.20.1) asks the homeserver again for one
  that its event cache lacks, and again for each failure.
- **While it is looked for, nothing is sent**, since the message would
  go out as no reply. The composer says that the message is being
  loaded.
- **Where it is not found, or was deleted, or its sender is ignored**,
  the draft is not sent either, and the composer says why
  (**proposed**). `escape` drops the reply target and keeps the text;
  after a failure *Try again* is there too.
- **One that cannot be decrypted can be answered**, as a row of the
  timeline that cannot be decrypted can. One that another account's keys
  decrypted asks first (D46).

Reason: the draft was written as an answer, and its author should not
have to go and find the message again to send it.

### D710. A link can open a setting: `kyubi://settings/<key>` (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for a copy button on every setting, which
gives an address that opens the setting when it is clicked in a message
in Kyubi, in a form that can later name more than settings, and that
nobody can misuse.

- **The form.** `kyubi://`, in any ASCII case, then a *kind*, `/` and a
  rest. A kind is one to 32 of the small ASCII letters, digits and `-`.
  A rest is one or more ASCII letters, digits and `. _ ~ % / ? = & + -`.
  The whole is at most 1,024 bytes. It is an *app link*.

- **One kind exists: `settings`.** Its rest is a setting's key as the
  settings files spell it: one to 128 small ASCII letters, digits, `_`
  and dots, where no dot stands first, last or next to another. So
  `kyubi://settings/appearance.theme` names one setting. An app link of
  another kind, or with a rest that is no key, is *unknown*: Kyubi says
  that this version does not know what it opens, and does nothing. There
  is no version number (**proposed**): what a kind means never changes,
  and another meaning gets another kind.

- **An app link only shows something.** It holds no value, no scope, no
  account, profile or room, and no action's name. Opening one changes no
  setting, sends nothing, contacts nothing and answers no question. A
  new kind needs a decision record and must keep to this; one whose
  target would do more asks first, as a Matrix link does before a join
  (LA-10).

- **The reader's own setting.** The settings open on the reader's own
  values: on the tab they already show, else on the profile's, since
  every tab lists every setting. The link says nothing of what the
  sender has set, nor of any account of theirs. A key that this version
  lacks is answered with a plain sentence that does not repeat it.

- **No key or click meant for something else changes the setting.** A
  link to a web page asks first, and `enter` answers it, so somebody who
  takes a link to a setting for one presses `enter` at once; and the
  second click of a double click lands on what the first one opened. The
  sender chose the setting, so either would change what the sender
  wants. An editor that a link opened is therefore *guarded*:
  - a key that would change, reset or edit the setting does nothing the
    first time but say that a link opened it, and acts when it is
    pressed again a second or more later. A press before that does
    nothing either and starts the second again. A key that is held never
    acts, since the window also drops its repeats until it is released
    ([Held keys](ui-and-keyboard.md#held-keys)), however slowly a system
    repeats;
  - a click does nothing within a second of the opening, or of the last
    key or click that did nothing, and acts after it. That is so for a
    click on a control, on another setting, a section or a tab, which
    would lead away from what the link named, and on a copy button;
  - moving to another setting, section or tab by key, or to the search,
    is never held back, and ends the guard once that second is over.

  The second is **proposed**. A link does not open the settings either
  in the place of a panel that waits for the answer to a question.

- **In messages.** An app link typed as text is a link, found outside
  the web addresses of D266 and before the names of D269, and the target
  of an `a` in a `formatted_body` may be one. A link is drawn with the
  words it has, and its tooltip names the setting by its title in the
  reader's Kyubi, or says that this version does not know it. Every
  other scheme that HS-2 does not list is still dropped. A Markdown file
  in the media viewer (D571) holds such links as a message does, and one
  that names a setting closes the viewer as it opens.

- **What Kyubi sends** is the address as text, in Markdown too: the
  specification lets a client drop a link of a scheme it does not list,
  and then the address would be lost with it.

- **Copying one** is the action `settings_editor::CopyLink`, on a button
  beside the setting's title, on keys and in the command palette. It
  copies the address alone (**proposed**), without the setting's title:
  the key reads as one, and a text with more in it could not be handed
  to a program as an address.

- **What it tells others.** Who posts an app link tells the room that
  they use Kyubi. D23 is about what Kyubi adds by itself, and this is
  the person's own text; the settings editor adds none anywhere by
  itself. A click on one tells nobody anything.

What a link is, and what it opens, is decided by the core (component
141, KL-1 onwards; HS-3 for the target of an `a`). The shell looks the
key up among the settings and shows it.

What remains is persuasion: a message can lead somebody to a setting and
ask them to change it. The setting then stands before them with its own
title and description, and the change is theirs to make, as if they had
been told its name.

Reason: the owner's request. `vscode://settings/<key>` is
[the same form](https://code.visualstudio.com/docs/configure/settings)
for the same purpose. A web address, as Sable has, needs a site that
answers it, which would learn of every click made outside Kyubi.

### D713. A link to a message or a person says what it names, and asks the homeserver only where that tells it nothing new (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-25 that a link to a message find it, on the
computer or at the server, and show it in a tooltip with its room and
its sender, and that a link to a person show their name and picture.
Until this record the tooltip of a Matrix link was its address.

- **A person** is shown with their picture, their name and their user
  ID, as the room the link stands in knows them, or else as a direct
  chat with them does. The name is never the sender's: a link may call
  itself what it likes, so the user ID always stands with it.

- **A message** is shown with its sender, the name of its room and its
  text, cut after some lines. Where its room holds no name for the
  sender, since a homeserver tells a client only of members it has use
  for, the name is found as a person's is. The message is looked for
  among the messages the account has loaded, then in those it keeps on
  this device, and then at the account's own homeserver, by the way and
  under the rules of D690: one request at a time, in the account's turn,
  once, and only for a room the account has joined. A text that a
  spoiler hides stays hidden, and what somebody the account ignores
  wrote is not shown.

- **On hover, what is on this computer is always shown; the homeserver
  is asked only where `privacy.tooltips.look_up` lets it**
  (**proposed**). A request on hover tells the homeserver that this
  account has a link to that message before it, and when. In a room that
  is not encrypted the homeserver can read the link anyway, so what it
  learns is the moment. In an encrypted room it would learn a piece of
  what a message says, which nothing else tells it. So the values are:
  - `never`: nothing is asked for;
  - `unencrypted`, the default: asked for a link in a message that came
    in the clear, in a room that is known not to be encrypted;
  - `always`: asked for a link in an encrypted message too.

  Where it may not be asked the tooltip says that the message is not on
  this computer and that opening the link loads it. A click asks as it
  always has. The same rule holds for a picture that is not kept here,
  on top of the settings for media (`privacy.media.autoload` and
  `privacy.media.autoload_other_servers`). A picture that the homeserver
  does not hold yet it fetches from the server that has it, which so
  learns that somebody there looked, as it does of every avatar on
  screen.

- **A link in a text that only another account's keys decrypted (D46)
  asks nothing under any value**: the homeserver of the account that
  shows it would learn what that account could not read.

- **A link in a spoiler that is still hidden says nothing.**

- **No key is asked for either** where the homeserver may not be asked.
  A message that is on this computer and cannot be decrypted, and that
  only a link names, is no undecryptable row of the account's: a request
  for its key to the backup would tell which message the link means.

- **By key** the card of the selected message (`timeline::ShowLinks`,
  `g k`) shows the links of it, the first 50 and how many more there
  are: what a tooltip shows for a link to a person or a message, and the
  address of any other. It is of the kind of D267 and D514, and one of
  the three is open at a time. A link in it opens as a click on it in
  the message does.

- **The core decides** between those values
  (`kyubi_core::egress::link_looked_up`, EG-30). That the room is a
  joined one and that the link is not in a hidden spoiler comes before:
  for such a link nothing is looked up at all, on the device or
  elsewhere.

A link to a room keeps its address as its tooltip, and so does a link in
the document viewer.

Reason: a link to a message says nothing about where it leads, and to
open it to find out leaves the place one is reading.

### D714. A link to a person opens their profile (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-26 that a click on an @ mention open the
person's information and not ask about a direct chat. Until this record
a link to a user opened the direct chat with them, or asked whether to
start one (LA-9).

- **A followed link to a user opens the profile view of D440**, for the
  panel's account, as a click on a sender's name does: where the tab for
  rooms is, with the way back. It is one rule for every link to a user
  that somebody follows, a mention as well as another `matrix.to` or
  `matrix:` link, in a message, a document of the viewer and the card of
  D713 and by `link::OpenUri`, by mouse and by key (**proposed** for the
  links that are no mention). Whether there is a direct chat with them
  already changes nothing.
- **Writing to them is a button there.** The view opens the direct chat,
  or asks before it starts one, as it did.
- **Somebody the account has never met** has a view too. It names them
  by their user ID until their profile is there, and lists the account's
  rooms as rooms they are not in.
- **What it asks.** Opening the view is the user's own act, so the
  account's homeserver is asked for the profile, as D440 has it, and
  asks the person's own server when that is another. Who sends a link
  can so learn that somebody of the reader's homeserver followed it, if
  they run the server the link names: what a click on a sender from that
  server tells it too. The tooltip shows the user ID before the click
  and asks nothing for a person's name.
- **The profile's other accounts are not asked about a stranger**
  (**proposed**; narrows D442). D442 has every account of the profile
  ask its homeserver about the person whose view opens. A link can name
  somebody of a server its sender runs, made up for one reader. If a
  second account of that reader lives on that server, one click would
  have shown the sender that both are one person's. So the others take
  their turns only where the panel's own account knew of a room it
  shares with the person when the view opened, or when the user presses
  *Refresh*, and the view says that they were not asked. A room it
  learns of later changes nothing: the sender can invite the made-up
  person into one of the reader's rooms after the click. The same holds
  for the names of devices. For the sender of a message and for a member
  of a room, who share one, nothing changes.
- **Where a chat is what was asked for** it still is one: `/msg` (D461)
  and the navigator's dialog (D177) go by `link_opens` as before, and
  ask first.

The core tells the two kinds of link apart (`link_shows`, LA-12) and
says whether the others are asked (`others_asked`, PV-39).

Reason: the owner's request. A mention says who somebody is, and to look
at them should not end in a message to them.

### D720. Connections offer post-quantum key exchange first, by a setting (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that TLS prefer post-quantum key exchange
by default instead of only offering it, and then that it be a setting.
This amends D23, which had kept the order of matrix-sdk's default
feature set and answered [Q105](open-questions.md#for-the-user) with no.
The rest of D23 stands.

- **What went on before.** With rustls 0.23.46 kyubi listed
  X25519MLKEM768 last and sent a key share for X25519 alone. A server
  that takes the first share it can use, as rustls's own did, then
  settled on X25519 although both sides knew the hybrid (tested
  2026-12-23).
- **The default is rustls's own, from 0.23.49** (**proposed**):
  X25519MLKEM768, P-384, X25519, P-256, with key shares for the first
  two. Upstream moved while this was built. 0.23.48 (2026-12-03) puts
  the hybrid first whatever features are on, and P-384 before the
  256-bit curves; 0.23.49 (2026-12-11) sends the second share for P-384
  (both read in the published source).
- **P-384 before X25519** (**proposed**). Mozilla
  [announced the same order for Firefox](https://blog.mozilla.org/en/mozilla/post-quantum-transition/)
  on 2026-12-03, after this month's warnings about weaknesses in some
  classical public-key cryptography, whose details are not public. It
  costs no round trip with a server that has P-384, since its share is
  sent, and one more with a server that has only X25519. Another order
  of kyubi's own would stand out and gain nothing.
- **`network.key_exchange`**, `post-quantum` by default, or `classical`,
  which is the same without the hybrid (**proposed**). `classical` is
  there for a network device that cannot take the longer first message.
  So the hybrid is not even listed: a server that prefers it would ask
  for its share, and the second message would be the long one (seen
  against OpenSSL 3.5.9 on 2026-12-23, when `classical` still listed it
  last as rustls 0.23.46 did). A profile or an account may set it
  (D145), and a login into a profile takes the profile's from its first
  request.
- **On every route**: `direct`, `proxy`, `tor-external` and `tor`, for
  everything kyubi asks a server, since one function builds every
  client. The Tor helper's own connections to relays are arti's and stay
  as they are.
- **No server is lost by default.** The default offers what kyubi
  offered before, TLS 1.2 included, so a server without the hybrid
  connects with a classical group. `classical` loses only a server that
  takes nothing but the hybrid.
- **Never a silent second try with less.** Whoever can break the first
  connection could force it. A connection that fails for its longer
  first message fails like any other, and the setting's text names the
  way out.

The cost is to blending in. The homeserver, and whoever watches the
connection, can tell from the first message which rustls an app has and
which order it uses. With the default kyubi looks like matrix-rust-sdk
apps with rustls 0.23.49, and not yet like the many with an older one:
the lockfile of matrix-sdk 0.20.1 has 0.23.46, that of its `main` branch
0.23.48 (both read 2026-12-23). That difference shrinks as they update.
`classical` looks like no other app known to kyubi. An account whose
value differs from the other accounts' can be told from them by it.

This is about the connection to the server alone. Matrix's end-to-end
encryption has no post-quantum key exchange yet, and nothing in the
interface or the documents may suggest that messages have it.

Reason: traffic recorded today can be read once its key exchange is
broken, so waiting costs what is sent meanwhile. The hybrid is at least
as strong as X25519 alone. Blending in with old versions is worth less
than that.

### D730. A room that anyone may read can be read before joining it (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 whether a room could be read before its
invitation is accepted, and then for previews of rooms whose history is
open to everyone. A room's history visibility decides: only
`world_readable` lets somebody read who is not a member
([specification](https://spec.matrix.org/latest/client-server-api/#room-history-visibility),
read 2026-12-23). A direct chat is made with `shared`, so an invitation
to one shows nothing, whatever a client does.

- **What it is.** A panel with the room's latest messages, read only,
  under a head that names the room, its topic, how many are in it and
  the account that reads, with the way in: *Join*, *Accept* where the
  account is invited, or *Ask to join* where the room takes requests
  (D740), for the room that was read. It is the event panel's kind of
  panel (D68), so selecting, copying, links, spoilers and the media
  viewer work in it as they do there, and nothing that writes is
  offered.
- **Where it is offered.** The question before a Matrix link's room is
  joined; a room of a space in the space browser; the address in the
  dialog that joins a room; and an invitation. In each a button, a key
  and a palette entry. On an invitation to a direct chat the button is
  left out, since it could only say no; the key and the palette entry
  answer there too (**proposed**).
- **It says plainly when there is nothing to read.** Six things keep a
  preview empty, and each has its own words: the homeserver knows no
  such room or does not show it to this account; only members may read
  the room; the room is open, but the homeserver gave no messages, most
  likely because nobody on it has joined; the room is open and has no
  messages that anyone may read; none was found so far and older events
  are left to look through; a request failed. Except in the first, the
  way in stays offered. *Load again* that fails keeps the messages on
  screen and says so (**proposed**).
- **What it draws.** Messages, stickers, polls and encrypted messages,
  with the latest edit by the sender applied. Deleted messages, the
  messages of people the account ignores, and changes of membership or
  of the room are left out, and so are reactions (**proposed**). An
  encrypted message says that it cannot be read before joining.
- **It does not follow the room** (**proposed**). It shows what was
  there when it was loaded; *Load again* fetches the newest. No
  homeserver that was tried sends updates for a room that nobody of the
  account's is in (D731).
- **Nothing of it stays.** The messages are in memory only, never in the
  account's store, the search index, the inbox, an unread count or a
  notification, and go with the panel. A panel does not come back after
  a restart (D268). Pictures are the exception: one that loads is kept
  as any received picture is, encrypted in the account's media store.
- **It opens only where the user still waits for it.** Whoever went on
  to another room, closed the question or typed something else keeps
  their place, since the next key could be the one that joins.
- **Joining replaces it.** Once the account is in the room, the preview
  gives its place to the room's timeline, or to the tab of a space,
  which has none.

What may be asked for, which messages are drawn with which text, and
what the panel says are `kyubi_core::room_preview`'s (component 143 of
[verification.md](verification.md#143-previews-of-rooms-not-joined)).

Reason: whether to join is easier to judge from what is said in a room
than from its name, and joining tells everybody in it. A room that is
open to all already lets the homeserver give its messages to anyone who
asks.

### D731. What a preview asks the homeserver, and what homeservers allow (accepted; the choices listed as proposed are proposed)

- **Only the user's own act asks.** Nothing is requested, and no button
  is hidden or shown by asking, until the user chooses the preview, asks
  for older messages or asks again. The account is the one whose panel
  or dialog it was chosen in, and the head names it (D11). The other
  accounts are not asked, nor does the preview say that one of them is
  in the room.
- **Two requests, in this order.** The room's summary
  (`GET /_matrix/client/v1/room_summary/{roomIdOrAlias}`, Matrix 1.15),
  with the servers the link or the space names; and only where that says
  that the history is open to everyone, the newest messages
  (`GET /_matrix/client/v3/rooms/{roomId}/messages`), 20 at a time, with
  the filter the SDK itself uses. Where the messages are few among other
  events, up to five such requests follow each other for one act. A
  preview holds at most 2,000 events, whatever the homeserver sends
  (**proposed**).
- **Not the SDK's own preview call.** matrix-sdk 0.20.1's
  `Client::get_room_preview` falls back to the public directory and to
  the room's whole state and member list. Kyubi asks for the summary
  alone. On a homeserver that does not offer Matrix 1.15 the SDK sends
  that one request on the path MSC3266 had before.
- **One room.** A preview stays with the room its first summary named. A
  later summary that names another one, since an alias was moved, is no
  answer, and *Join* joins the room that was read, by its ID.
- **One permit, one request.** The SDK's retries are off: a request that
  fails is told, and *Load again* is the user's.
- **No sign of the reader in the room.** No receipt, no typing notice,
  no membership and no presence. The homeserver learns what the account
  reads. Where the summary or older messages are not on it, it asks the
  room's other servers, which learn that somebody on it asked.
- **Names and pictures** are those in the member events that come with
  the messages; no profile is asked for. Pictures follow the account's
  media settings as in a room whose people the user does not know: they
  wait for a click unless `privacy.media.autoload` is `all`. The
  settings are those that hold in that room, its own and its spaces'
  among them, and it counts as public (`[public]`).
- **A route is the account's own** (D6), as for every request it makes.

What homeservers do, tried on 2026-12-23 with Synapse 1.167.1 (two
federated servers) and tuwunel 2.1.0, each with an account that had
never been in the room:

| Room | Synapse | tuwunel |
|---|---|---|
| world readable, on the account's homeserver | all messages | all messages |
| `shared`, not invited | refused (403) | refused (403) |
| `shared`, invited | refused (403) | an empty page |
| was `shared`, then opened to all | what was sent since | what was sent since |
| was open to all, then `shared` | refused (403) | refused (403) |
| left by the account | up to when it left | later ones too |
| on another server, nobody of the homeserver's own in it | refused (403), although the summary says it is world readable | not tried |
| on another server, somebody of the homeserver's own in it | all messages | not tried |

An invitation alone does not make a homeserver take part in a room.
Synapse's sliding sync gives no updates for a room the account is not
in.

Reason: a preview tells the homeserver what interests the user, so it is
asked for and never guessed. The summary is asked first because it says
why there is nothing to read, which the refusal of the messages does
not.

### D740. Asking to join a room (accepted as a feature; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for knocking: asking to be let into a room
whose join rule is `knock` or `knock_restricted`
([Matrix v1.18, Knocking](https://spec.matrix.org/v1.18/client-server-api/#knocking-on-rooms)).
Until this record a request could be withdrawn (D280) and answered
(D473), but not made.

- **One path.** What an account may ask, and what each ask leads to, is
  `kyubi_core::knocking`
  ([verification.md §144](verification.md#144-asking-to-join)).
  `kyubi_matrix::account::knocking` is the only place that sends a
  request to join, and takes the core's permit, which names the room and
  the reason.
- **"Ask to join" stands in place of "Join"** where the room's rule is
  known to be `knock`: in a space's browser, on a room's link or
  address, in its preview (D730) and in `/join`. For `knock_restricted`
  the account tries to join first, since it may be in one of the rooms
  the rule lists. When a join is refused as forbidden, kyubi reads the
  room's summary and opens the question if the room takes requests.
- **The question names what becomes visible**: the account it is sent
  as, and that the room's members see its user ID, name and picture and
  the reason, which is not encrypted and stays in the room's history
  even if the request is withdrawn. It is asked every time. `enter`
  alone does not send it.
- **The reason is optional**, plain text and at most 500 characters. A
  longer one is refused, not cut (**proposed**). Blanks at its ends are
  dropped, and one that holds nothing else is not sent.
- **`/knock`** takes one room, a reason and `--via`, and opens the same
  question with the reason filled in. `--yes` answers it beforehand
  (**proposed**).
- **An ask ends** after two minutes (D280). Within them matrix-sdk
  0.20.1 sends it again after a 429 or a server error: its `knock` takes
  no request configuration, and a request of kyubi's own could not note
  a room that is new to the client's store.
- **It goes to the room the question was about.** An alias is looked up
  again when the user agrees. If it leads to another room by then,
  nothing is sent.
- **The question opens only where the user still is.** The homeserver
  can take seconds to answer, first to a join and then about the room.
  Who has begun to type or gone elsewhere since they pressed the button
  is told so in the status line, since a `y` of their text would answer
  the question.
- **Nothing is joined by itself.** A request that is granted comes back
  as an invitation, which the user accepts like any other
  (**proposed**): it may come days later, when the user no longer waits
  for it, and joining tells the room that they are there.

Reason: asking is the one way into such a room, and it shows a stranger
who the user is before the user has seen anything of the room. So it
says so first, and goes nowhere by itself.

### D741. A request to join says what became of it (accepted; the choices listed as proposed are proposed)

- A room the account has asked to join stays in the navigator, marked as
  waiting. Its panel says that the request is waiting and has "Withdraw
  request" (D280).
- When the homeserver tells of an answer, the status bar says so without
  the room's name, and the panel shows it: let in (the invitation takes
  the panel over), turned down, with the reason given, or banned. A
  request the user withdrew, here or on another device, is not told as
  an answer. Which of these a change of membership is, is the core's.
- A homeserver does not always tell: tuwunel 2.1.0 tells a new
  connection nothing of a room the account is out of (checked on
  2026-12-23), so a request answered while kyubi was closed would wait
  for ever. While a request waits, kyubi therefore asks the homeserver
  for the account's own membership too: after a start, 10 s after asking
  and once an hour. Where it says twice, 45 s apart, that the request is
  over and no sync has said so, the panel says that it ended, or that
  the account is banned, without who or why, which only the sync tells
  (**proposed**). An invitation or a join is noted in the same way: a
  room that lets people in by itself can answer before the reply to the
  request, which the SDK then writes over the answer.
- A request that was turned down can be made again from that panel, by
  the same question (**proposed**).

Reason: asking and never hearing back is what makes people ask again.

### D742. Those who can answer a request are told of it, once (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for requests to be answered in the inbox.

- **The inbox has a tab "Requests"**, beside its notifications and
  invitations. It lists who asks to join which room, with name, picture,
  user ID and reason, for each room where the account may let that
  person in, turn them down or ban them, as `kyubi_core::moderation`
  judges it. The acts are those of the members view (D473), on one
  person, or on several that are marked, through the same path (D470).
  The members view keeps its list "Asking to join", which now shows the
  reason too.
- **Nobody else is told.** An account that could do nothing about a
  request, for want of power or because the user keeps the room
  read-only (D350), sees no count, no entry and no notification. The
  desktop notification goes only to those who could also turn the
  request down or ban who makes it (**proposed**): many rooms let every
  member invite, and none of them asked to be the doorkeeper.
- **A flood stays small.** At most 500 requests a room are listed, the
  newest first, with the count of all of them (**proposed**). The
  desktop notification names nobody and quotes nothing ("Someone asks to
  join a room"), and comes once a room and profile until the user has
  looked at the requests (**proposed**). Somebody seen who withdraws and
  asks again brings no second one, before or after that look, as far as
  those who asked are remembered, at most 2000 a room. The requests a
  start finds bring none.
- **It keeps to the quiet settings.** A muted room, quiet hours and "do
  not disturb" drop the notification; the count stays.
- **What a stranger wrote is untrusted**: plain text, at most 500
  characters shown, and their picture only as the media settings allow
  ([D190](#decision-records)).
- **What is asked of the homeserver**: the list of those who ask
  (`GET /rooms/{roomId}/members?membership=knock`), once a start for
  each joined room that takes requests and where the account may answer
  them, and again after a change there, at most once in ten seconds a
  room.

Reason: a request nobody sees is not answered. The person who knocks
chooses their name and what they write, so neither may reach the desktop
unasked, nor may their number.

### D760. One list holds what kyubi waits for in other projects, and a script checks it (accepted)

The owner asked on 2026-12-23 for one place for all that waits on
something outside, and a way to check on it. Until then such waits stood
in `TODO.md`, the questions, `deny.toml`, design documents and comments,
and were seen again only by chance. The first check found two that had
come unnoticed, one of them the way out of an ignored advisory.

- **[docs/upstream.toml](upstream.toml) is the list.** Each entry says
  what has to happen, what it holds up, what to do then, and how a
  script can tell. The item or question that waits keeps its own text
  and names the entry.
- **A check reads the thing itself** where it can: the source or the
  dependencies of a release on crates.io, a page of the project, or the
  state of an issue or a proposal. For a crate, only a release that is
  old enough counts.
- **A workflow runs it weekly** and keeps one issue in this repository.
  It says something only when something is new.
- **It reads and does nothing else.** It bumps no dependency, and writes
  nothing to another project. The requests do not name kyubi.
- **`just lint` holds the list and the documents together**: an entry
  that nothing names, a name without an entry, and a wait that says so
  in the usual words without an entry all fail.

Reason: a list that nobody must keep goes stale, so the lint makes it
part of writing down a wait. GitHub's own notices tell of a comment on
an issue, not of a release that has the fix, and would come from the
owner's account. Dependabot's version updates open a pull request for
each release, where nearly all of these waits are for one certain
change.

### D761. The Tor helper keeps its own workspace after arti 0.49 (accepted)

D5 named arti's next range for rusqlite as the time to look at the two
workspaces again. arti 0.49.0 (2026-12-01) has it: its `tor-dirmgr`
takes rusqlite below 0.43, so one Cargo graph would resolve, with
matrix-sdk 0.20 as with 0.21. `tor/` moves to arti 0.49 on 2026-12-23,
and D5 stands, for these reasons in place of its first:

- **The helper stays a process of its own**, because arti still ends the
  process on an obsolete consensus (Q6), so a shared graph would save
  build time alone.
- **The two need different SQLites.** Since D630 the root workspace's is
  patched to encrypt, and asks the core for a key at each new
  connection. arti's directory cache has no key and needs none, since it
  holds only what every Tor client downloads.

`tor/` may hold whichever rusqlite arti takes. What stays forbidden is
matrix-sdk in `tor/`, and arti in the root workspace.

What the bump changes in Tor's behaviour, read in the sources of the
crates at 0.48.0 and 0.49.0 on 2026-12-23. The TLS code is the same but
for one lint. The list of directory authorities and of fallback
directories is newer. An open channel to a relay is used again only
where its address still fits what the consensus lists, so a relay that
moved gets a new connection. A directory request may take 60 s without
an answer, where it was 10 s. These are arti's own defaults, which kyubi
does not change, so that it looks like other clients on arti.

### D770. A log event's level says who needs to see it (accepted)

The owner asked on 2026-12-23 for a review of the levels, since the log
filled with `layout.save_prepared` and `layout.written` at every change
of the layout. Nearly every event was `info`, failures included: a
layout that could not be written had the level of one that was.

- **The levels.** `error`: something stopped or was lost and does not
  come back by itself. `warn`: something failed or was unsafe to do, and
  kyubi goes on. `info`: an account, a profile, Tor or the encryption
  changed its state, or the user did something that lasts. `debug`: a
  step of the ordinary work. `trace`: one item of many inside a step.
  The table with examples stands where an event is declared, in
  `kyubi-matrix`'s `log_events.rs`.
- **What repeats while kyubi is merely used is `debug`**: saved layouts,
  opened timelines, read receipts, stored drafts, answered lookups.
- **A failure is never below `warn`.** An event that says how something
  ended has two levels, such as `debug|warn`, and `log_events::ended!`
  picks one by the outcome. Avatars and previews that load by themselves
  are the exception.
- **A test holds the calls to the declarations.** It reads every call in
  kyubi's sources and compares its level and its fields with what the
  event declares.
- **Automation sessions log `debug`** of kyubi's own events unless
  `RUST_LOG` or `--log-filter` says otherwise, since tests and agents
  wait for them and the data is synthetic.

The default filter stays `warn,kyubi=info` (D34). Reason: the default
log then holds what happened and what went wrong, in few enough lines to
read, and the filter opens the rest.

### D780. A view that belongs in a dock goes back there when it is closed elsewhere (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 that a tab moved out of the bottom dock
returns to it when the tab is closed. Until then it was closed, and the
dock was without it until it was opened again.

- **Which views.** Each view that opens in the bottom dock belongs
  there: the log (D108) and the inbox (D430), and any that follow them.
  A view of another kind closes as before, also when it has been in a
  dock (**proposed**): a room dragged through a dock is still closed
  with one press.
- **When.** Closing such a panel anywhere but in its dock moves it back,
  by the X, a middle click, the menu, a key, or an action that closes
  its group, the group's other tabs or the other groups. In its dock,
  `panel::Close` closes it as D160 has it, so two closes remove it.
- **By kind, not by history** (**proposed**). Whether the panel was ever
  in the dock is not kept. So it holds after a restart, in a saved
  layout, and for a log opened in the centre from a new tab.
- **Quietly** (**proposed**). The tab comes after the dock's front tab,
  which stays in front. A dock that is hidden stays hidden, also when
  the panel had been its only tab, and the status line then says where
  the panel went. The focus goes where a close would have left it.
- **No second one.** While another panel shows the same view, the panel
  closes.
- **Not in the closed list.** Nothing was closed, so
  `workspace::ReopenClosed` brings back what was closed before it.
- **Where the rule lives.** `kyubi-core::layout` answers which panels go
  back ([component 148](verification.md#148-where-a-closed-panel-goes));
  the shell asks before it closes anything, and moves them with the
  layout's own edits.

Reason: the owner's request. The dock is the place these views are
looked for, and closing a tab in the centre says that it is in the way
there, not that the view is to be gone.

### D790. One kyubi per data directory, by the system's lock on a file (accepted; the choices listed as proposed are proposed)

Nothing kept a second kyubi off the data directory of a running one. It
synced the same accounts, and wrote the account list from the copy it
had read at its start, so an account added in one window was lost to the
other's next save.

- **The lock.** A running kyubi holds the operating system's lock on
  `<data>/kyubi.lock` (`File::try_lock`: `LockFileEx` on Windows,
  `flock` elsewhere). The system lets go of it when the process ends,
  however it ends, so nothing is left to clean up after a crash. The
  file is empty and is never deleted: a kyubi that made it anew would
  lock another file.
- **From before the keys until the accounts have ended.** It is taken
  before anything of the data directory, the settings or the keyring is
  read, and let go of when the accounts' runtimes are gone. It is held
  while the passphrase window shows.
- **A start waits eight seconds** *(proposed)* for one that is quitting,
  whose accounts may take five, then says that kyubi is running and
  ends. In a release build on Windows a dialog says it; on Linux only
  the terminal does.
- **A file system without locks refuses the start** *(proposed)*: kyubi
  cannot tell then whether it is alone. `keys.enc` and the move of the
  databases need such a lock already (D392, D630).
- **`keys.lock` stays.** D392 notes that no single-instance lock exists;
  now one does, and the writers of `keys.enc` keep the lock of their own
  all the same.
- **What takes no lock**: `kyubi config` and `kyubi logs`, which only
  read files. `kyubi-ctl` tries the lock to tell whether an instance is
  alive, and lets go of it at once.

Reason: a process ID in a file outlives a crash and is given out again,
a named mutex exists on Windows only, and a socket says who answers, not
who may write. Zed and VS Code use such a socket besides, to hand a file
to the window that is open; kyubi's own hand-over of links comes with
their registration.

### D794. A request that takes long is said over the composer (proposed)

matrix-sdk repeats a deletion for up to 15 minutes while the homeserver
answers it with a fault of its own (B208), and what is written after it
stays "sending" without a word. D251 left that unsaid.

- **After 15 seconds** in which the same request was the room's first,
  nothing failed and no file was being uploaded before it, the bar over
  the composer says that it is still on its way, that kyubi keeps trying
  and that what is written after it waits. It offers no button: the SDK
  can neither send such a request again nor take it back. It goes once
  the request is out, and once it has failed the bar says that with
  D251's ways out.
- **The account does not wait with it.** A message taken back while it
  is on its way is redacted by the SDK with the room's queue locked.
  Kyubi waits 5 seconds for that lock before it sends, edits or deletes
  something in the room, and then refuses with the reason. A room that
  is opened meanwhile opens as soon as the lock is free. Every other
  room goes on as always.
- **Which and when** is the core's (ME-13).

Reason: 15 seconds are longer than a message takes over Tor and shorter
than the user takes to wonder. A limit on the SDK's own repeating needs
a change upstream (`sdk-redaction-retry`), or one for all requests of
the client, which would change when a sync gives up (D107).

### D800. Kyubi comes as an installer for Windows and an AppImage for Linux (accepted for the kinds, D826; the tools and details proposed)

The owner chose on 2026-12-23 that a first release is usable and
installable, with the kinds of package D826 names.

- **Windows: `Kyubi-<version>-x86_64-setup.exe`**, made with NSIS from
  `packaging/windows/kyubi.nsi`. It installs for one user in
  `%LOCALAPPDATA%\Programs\Kyubi`, asks for no administrator, and makes
  the Start menu entry, the line in Windows' list of apps and the name
  and picture that notifications show. It never replaces a kyubi that is
  running: it asks for it to be closed, and with `/S` it ends with exit
  code 2.
- **Linux: `Kyubi-<version>-x86_64.AppImage`**, made with `mksquashfs`
  and the AppImage project's static runtime. It runs as it is, and
  `--install` copies the program to `$XDG_DATA_HOME/kyubi-app` with a
  link in `~/.local/bin`, a menu entry and icons. An installed kyubi
  needs neither FUSE nor the file it came from. `--remove`, or the
  installed `setup --remove`, takes all of it away again.
- **The same places as `just app-install`** (D93), so that the two
  replace each other.
- **Accounts, messages and settings are never touched**, by an update or
  a removal. The removal says where they are.
- **`kyubi-tor` lies beside `kyubi`**, where kyubi looks for it
  (`HelperCommand::beside_executable`).
- **No link types.** A package registers nothing for `matrix:` or
  `kyubi:` links. Kyubi writes and removes those entries itself, when
  the user switches them on or off.
- **The licences of others** come along in `THIRD-PARTY.txt`, collected
  from the locked crates (`scripts/third_party.py`).
- **Built and tried on CI.** `packages.yml` makes both after each build
  of the app, and installs, starts, updates and removes them on new
  machines: seven Linux distributions in containers and a Windows
  runner. They stay CI artifacts until the owner publishes a release.
- **The version** is the workspace's, and between releases the commit's
  time and hash too, so a later build has a higher version.

Not taken, each read on 2026-12-23:

- *MSIX* cannot be installed unsigned by an ordinary user.
- *WiX and MSI* bring a per-machine model and no gain for one user.
- *Inno Setup* asks commercial users to buy a licence and compiles on
  Windows only. NSIS is free for any use (zlib licence) and compiles on
  Linux, so one CI job makes both packages.
- *Flatpak* confines the Tor helper, the keyring and automation in ways
  that need work of their own; *.deb* and *.rpm* need one build for each
  family. Either can follow.

Reason: the fewest files that cover the two systems without an
administrator, a store or an account anywhere.

### D801. Release binaries hold no build paths and run on older systems (accepted)

Three faults of the binaries that `app.yml` built until 2026-12-23,
found by reading them (B811, B812, and `TODO.md`'s "Build paths in a
release binary"). `scripts/release_build.py` is the one way to make a
release binary, for `app.yml` and for `just release-check`. It runs
`cargo build --release` with these settings, which leave the crates and
the profile as they are:

- **Paths are renamed.** `--remap-path-prefix` for rustc and
  `-ffile-prefix-map` for the C compilers name the home directory, the
  cargo home, the toolchain and the checkout `/builder`, `/cargo`,
  `/rust` and `/kyubi`. `scripts/build_paths.py` then reads the finished
  file, as bytes and as UTF-16, and the build fails on a path of the
  building machine. Reports of a panic keep their crate, file and line.
  Microsoft's compiler has no switch that renames; `/d1trimfile:` in the
  variable `CL` cuts the directory off instead. It is undocumented, so
  the scan is what vouches for it (tried on CI on 2026-12-23, for a path
  with a space too).
- **Linux builds on Debian 12**, in Docker's official Rust image, pinned
  by digest. A program asks for the C library of the system it was built
  on: built there, kyubi runs on every distribution with glibc 2.36 or
  newer. `scripts/package.py` refuses one that asks for more.
- **Windows links the C runtime in** (`+crt-static`), because a clean
  Windows has no `vcruntime140.dll`. `scripts/package.py` refuses a
  program that needs a DLL outside its list.

Kept out: `-Z trim-paths`, which is unstable, and shipping Microsoft's
redistributable, which needs an administrator.

Reason: a user who shares a binary they built would share their user
name, and a package that starts only on the newest system is none.

### D810. The mark in the window bar opens the menu of Kyubi as a whole (accepted)

What acts on one message, room or panel has a button or a right-click
menu ([D161](#decision-records), [D200](#decision-records)). What acts
on the app as a whole did not: read in the code on 2026-12-23, a search
through every room, the zoom, "do not disturb", a closed tab and the
layouts were reached by a key or by a command's name typed into the
palette.

- **The way.** Kyubi's mark at the left end of the window bar is a
  button. A click or a right click opens a menu of `context_menu` with
  the subject `App`: search the rooms of the focused account; new tab,
  reopen closed tab; do not disturb; zoom in, out and back; layouts,
  reset the layout; inbox, accounts, settings, log, and the status bar
  while it is hidden; quit. What `Workspace::idle` says would do nothing
  is left out, as the palette leaves it out.
- **At rest** the bar gains a small arrow beside the name, which goes
  with the name in a narrow window. While no profile is connected the
  mark stays a picture.
- **No new action.** Each entry is an action that had a key or a palette
  entry before.

Reason: it holds what a menu bar would, in the corner where one starts,
and one button for all of it keeps the bar as quiet as D200 asks. A row
of icon buttons would crowd the bar with what is seldom used.

### D811. A verification opens as a preview and is kept once used (accepted)

Verification opened in a split beside the account manager that started
it, where everything else a click opens takes the one place
([D205](#decision-records)). As a plain preview it would lose something:
closing the panel drops a recovery key that is shown once, an open
recovery-key field and a question, and the next click closes a preview.

- **It opens as a preview**, from every way in, as the settings and the
  accounts do.
- **It becomes an ordinary tab** (`panel::KeepOpen`'s edit,
  `pin_preview`) at the first thing done in it that acts on the account,
  when another person is asked to verify from outside it, when a request
  from another device arrives while it is open, and when it draws a
  recovery key, a verification that can still be cancelled or a reset
  that runs, also one that began before it opened. Moving the selection
  between verifications does not keep it.

Reason: looking leaves nothing behind, and what goes on there cannot end
unseen. Making it an ordinary tab from the start would put a tab bar
before everybody who only looked. The shell has no rule of its own about
what still runs: the core says it (KV-1, IR-10).

### D796. An audio file keeps only what a player needs (proposed)

`lofty` removed the tags it knows from an audio file and then also
judged the result, so a part it does not know was sent without a word: a
recorder's `bext` chunk with its serial number and the time, or the time
of a recording in an M4A file (B807).

- **Keep lists, as for images.** For WAV, FLAC and M4A the core names
  what stays (AT-47 to AT-53), and everything else goes. An MP3 keeps
  its frames, an Ogg file its one stream.
- **What cleans does not judge alone.** kyubi's own walk removes the
  parts, and the result is clean when the walk and `lofty` both find
  nothing. Only an Ogg file's comments are still `lofty`'s to remove.
- **What cannot be read is asked about**: samples a cut-off recording
  does not count, bytes behind a FLAC file's last frame, a second Ogg
  stream, a track of chapter titles or pictures, a format the lists do
  not know. kyubi leaves those as they are, since a wrong cut would lose
  sound. The same goes for a second file behind the first, for anything
  between an Ogg file's pages or a FLAC file's frames, and for a header
  that is longer than what it says.
- **What someone hid on purpose is not looked for.** A part that a
  player needs can carry bytes that no player reads, such as a table of
  an M4A file that nothing uses, and those stay.
- **What is not played is asked about**: more than a second that an edit
  list hides in an M4A file, as when a recording was cut in an editor,
  and bytes among the samples that no sample names. In a file of
  fragments the second is not looked for.
- **Nothing in an M4A file moves.** What goes is written over with
  zeros, so a cover's bytes are still sent as zeros. Removing them with
  `lofty` 0.25.5 broke the sound of a file in fragments.
- **The sound itself is not touched.** Many MP3 and AAC encoders write
  their name into a frame, and how a file was encoded can tell which
  encoder made it. An M4A file's `ftyp` names a family of programs too.
  Only encoding it again would change that, at the cost of its quality.

Reason: a sound can say who recorded it, when and with which device as
well as a photo can, and D16 lets nothing be sent that kyubi found and
did not say.

### D812. What stands at the window's edge takes its last pixel (accepted)

A pointer thrown at the edge of a maximized window stops there, which
makes a target at the edge the easiest one to hit. Kyubi wasted it: a
tab group's one-pixel frame, a scroll bar's inset and the space round
the window bar's buttons owned the outermost pixels. The owner asked for
these targets on 2026-12-25.

- **The window bar's controls are as high as the bar**, with the same
  drawing inside.
- **Along the other sides the pointer is moved inwards**: a listener
  before all others stops an event in a narrow band and sends it again
  from just inside. The media viewer has a band at the top as well. A
  side the app itself resizes the window by has none.
- **A selection of text is not moved** once it began elsewhere.

Reason: one rule for the window covers every panel, those not yet
written too, and changes no drawing. Extending each control by itself
would have to be remembered for each new one, and cannot reach through a
frame. The window bar is not done the same way because Windows asks what
is under the pointer there before it sends a press, to move, snap and
close the window.

### D813. The log opens with a chord in the default keys (accepted)

The owner asked for a log button in the status bar on 2026-12-25. There
was one (D436), but nobody could see it: its icon was drawn without a
colour, which GPUI does not draw at all (B822). Its tooltip had no key
either, since only Vim's keys reached the log.

- **`secondary-shift-l` runs `workspace::OpenLog`** in the `kyubi`
  preset, beside `secondary-shift-m` for the inbox. The `standard`
  preset keeps the chord for the right dock.
- **The tooltip of a button that shows a view** has the toggle's key, or
  while the view is not shown the key that opens it.
- **A test reads the sources**: every icon names its colour.

### D814. The log's button counts the warnings and errors nobody has seen (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-26 for a badge on the log's button, "for
warnings and above". It supersedes D436's "It carries no count".

- **What counts**: every record of level `warn` or `error` that was
  stored in the log, Kyubi's own and the libraries', of every profile,
  since the log was last on screen. The count goes on from the start of
  the run, so what went wrong before the window opened is in it.
- **A record the full log has dropped still counts** (**proposed**). The
  log holds the newest 4,096 records, so the badge can say more than the
  panel lists. The other choice lets an error nobody saw leave the count
  by itself.
- **What clears it**: a log panel on screen, in any window. The window
  that shows one has no badge, and what its panel has read counts as
  seen in every other window. What the panel's filter leaves out counts
  as seen too (**proposed**). A window that is not drawn, as a minimized
  one may be, shows nobody the log, so it clears nothing.
- **An error is louder than a warning.** With warnings alone the badge
  is as quiet as the inbox's. With an error among them it is in the
  danger colour and has an exclamation mark before the number, so that
  nobody needs the colour to tell (**proposed**). The number is that of
  both together.
- **The button says it in words** to a screen reader and in its tooltip:
  how many errors, and how many warnings.
- **It costs nothing at rest.** The windows wake when a warning or an
  error is stored and when the log was seen, at most four times a
  second, and nothing asks in between. A wake that comes too early is
  put off, never dropped.
- **The core decides** what counts, what is unseen and how loud the
  badge is (`kyubi_core::log_badge`,
  [verification.md §151](verification.md#151-the-badge-of-the-logs-button)).

### D820. M6 ends with a usable, installable release, and the rest is M7 (accepted)

M6 asked for every *Verified core* item to be closed. Each new feature
adds a component with its tests and passes, so the list grew faster than
it closed (44 components on 2026-12-18, 86 on 2026-12-23) and the
milestone had no end. The owner chose the new contents on 2026-12-23:

- **M6 keeps** what could hurt or stop a user: known bugs of kyubi's own
  that lose data, leak something or act as the wrong account; weak
  specifications in those three areas; daily use by the mouse alone and
  by the keyboard alone; and a package for Windows and for Linux.
- **M7 takes** the rest of the open items of the sections M6 closed: the
  further independent tests and mutation passes, benchmarks, fuzz
  targets, what built features still leave out, dependencies, and macOS.
- **A new feature's own rules stay.** It still lands with its proof, its
  audit and its ledger entries, and a new bug of the three kinds above
  counts against M6.

[milestones.md](milestones.md#m6-first-usable-release) lists the items.
This also answers Q501: the mouse gaps count for M6.

### D821. Kyubi asks before one of the user's accounts reaches another (accepted)

An invite or a direct chat between two accounts of the user shows both
homeservers that they belong together (D11, D37). The owner decided on
2026-12-23, answering Q312, Q239 and the first part of Q258:

- **Asked every time.** An invite whose invitee is another account kyubi
  holds, and a direct chat with one, from a link, the members view or
  the room dialog, asks before anything is sent. The question names both
  accounts and says that their homeservers will see the link.
- **Every account counts**, those of other profiles too, and the list a
  verification is refused by (KV-13 to KV-16) is the same one.
- **The cost, accepted.** The question, or the refusal, shows in one
  profile's window that another profile holds that account.

Whether to ask is the core's, over the acting account, the user ID typed
and the accounts held (D15). Parts 2 to 4 of Q258 (a locked account, a
list that was not read, the spelling of a typed ID) stay open. Not built
yet: [TODO.md](../TODO.md), "Ask before one of the user's accounts
reaches another".

### D822. An onion address that ends in a dot is refused (accepted)

`http://name.onion.` is an onion host to kyubi's rules and an ordinary
name to C tor, which would hand it to an exit relay (read from the
source, not tested). The owner decided on 2026-12-23, answering Q310:
account policy (NP-1) and the hop rules (EG-16, EG-25) refuse an onion
host written with trailing dots, whichever Tor an account uses. Taking
the dots off was the other choice; a refusal needs no second spelling of
a host. Built 2026-12-23 (NP-10, EG-28).

### D823. The name typed at login is dropped from the log (accepted)

matrix-sdk's `info` record of a login holds what the user typed in the
field `identifier`, and the redactor leaves a localpart typed alone. The
owner decided on 2026-12-23, answering Q329: the logging layer drops the
field, as it drops the device ID and key fields (D78). Whether the
homeserver's port stays was not asked, and it stays. Built 2026-12-23 in
`kyubi`'s `logs.rs`.

### D824. The navigator's selection follows its room (accepted)

The selection was a place in the list, so a new message could put
another room under it. The owner decided on 2026-12-23, answering Q322:
after a change of the list, the folds or the order, the selection is on
the room it was on, and moves to the nearest row when that room leaves
the list. Which row is nearest is for the specification to say, in
`kyubi_core::navigator` (D15). Built 2026-12-25 (`kept_row`, NV-9): the
row now at the room's old place, or the last one.

### D825. On Unix the directory check reads the owner too (accepted)

A directory with mode `0700` that another user owns passes a check of
the mode alone, although that user reads everything in it. The owner
decided on 2026-12-23, answering Q159's question of who may own it: the
check refuses a directory whose owner is neither the user kyubi runs as
nor root, as arti's `fs-mistrust` does. ST-11 and ST-12 take the two
user IDs, compared in the core. Not built yet: [TODO.md](../TODO.md),
"The Unix startup check of file modes".

### D826. The first release has a Windows installer and an AppImage, unsigned (accepted)

The owner chose on 2026-12-23:

- **Windows:** an installer for one user that asks for no administrator
  rights.
- **Linux:** one AppImage.
- **No signature on the installer** for the first release. Windows then
  warns at each new version until the user goes on, and a company's
  policy can block it
  ([Microsoft, read 2026-12-23](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation)).
  SignPath signs open source projects free of charge in its foundation's
  name, but only what is already released, and asks that the project
  list its team ([terms, read 2026-12-23](https://signpath.org/terms)).
  That is a choice for a later release.

Neither package checks for updates (inventory row 22 of
[privacy-and-security.md](privacy-and-security.md)). Not built yet:
[TODO.md](../TODO.md), "Packages for Windows and Linux".

### D830. The taskbar icon has a badge that counts what notifies (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for unread messages that notify to show as
a counter on the taskbar icon, on as many systems as can be, with
settings, and for one total over accounts and profiles.

- **What it counts.** The unread messages that notify at their room's
  level ([D500](#decision-records)): in a room at `all`, which a direct
  message is by default, every message; at `mentions` and `quiet`, the
  mentions and keywords; at `mute`, none. It is the count the inbox uses
  (NL-6). The number on a room (D501) still counts mentions alone.
- **What it counts too much.** At `all` matrix-sdk's count of a room's
  unread messages is taken, as in the inbox. It holds some messages that
  do not notify: bots' notices, messages of a sender the user muted, and
  those that another of the user's accounts wrote.
- **What is left out.** A room or account under a timed mute (D340).
  Quiet hours, "Do not disturb" and `notifications.enabled` do not
  change the count: they hold back what would interrupt, and the
  messages are still unread, as D341 has it for the marks
  (**proposed**). An invitation counts for nothing, since none is
  notified. A reply in a followed thread notifies but is not counted
  yet, because matrix-sdk counts a room without its threads.
- **One total.** The sum over the profiles whose accounts run, shown or
  in the background. Each of them notifies already, whatever the window
  shows. `notifications.badge_profiles` set to `shown` counts only the
  profile the window shows. An account that is signed out, paused or has
  stopped counts nothing, since nothing read elsewhere would ever take
  its messages off (**proposed**).
- **A room that several accounts of one profile are in counts once**, by
  the account in which most messages count (**proposed**). A
  notification tells of a message once for all of a profile's accounts
  (NT-4). The counts do not say which messages they are of, so where two
  accounts are mentioned in two different messages of one room, the
  total is one too low. Adding the two would count every message of a
  room at `all` twice, which is the common case. Two profiles in one
  room count apart, since each notifies by itself and nothing joins
  their accounts (D134).
- **The window's title** has the same total, whatever
  `notifications.badge` says. This amends D501 and D504, by which it had
  the shown profile's mentions. It is so that a taskbar which shows
  titles does not show two numbers, and one without badges still shows
  the count (**proposed**).
- **How it looks.** `notifications.badge` is `number` (the default),
  `dot` or `off`. It and the other two settings are for all profiles
  together, since there is one icon.
- **What others can see.** The number is handed to the desktop, and on
  Linux to every program on the user's session bus. It names no account,
  room or profile. An automation session shows no badge (D64).

What is counted and shown is `kyubi-core`'s (`kyubi_core::taskbar`,
component 152 of [verification.md](verification.md)).

Reason: the badge answers "is there something I asked to be told about",
so it follows the levels and nothing else, and it stays until the
messages are read, where a notification goes away.

### D831. The taskbar icon flashes when a notification is shown and no window of Kyubi has the focus (accepted; the choices listed as proposed are proposed)

Asked for by the owner with D830.

- **When.** Each time a desktop notification is shown for a new message,
  while no window of Kyubi is the active one. So levels, mutes, quiet
  hours, "Do not disturb" and `notifications.enabled` hold it back as
  they hold back the notification. A notification that another account
  joins (NT-4) does not flash a second time.
- **How.** `notifications.flash` is `brief` (the default),
  `until-opened` or `off`. `brief` is a few flashes on Windows and one
  bounce of the Dock icon on macOS; `until-opened` goes on until Kyubi
  is opened. Windows keeps the button highlighted after the last flash
  until then. A Linux desktop knows only "wants attention" and draws it
  its own way, so there both are the same (**proposed**).
- **When it ends.** When a window of Kyubi becomes active, or when the
  count of D830 over all running profiles falls to nothing, as when the
  messages were read on another device (**proposed**).
- **An automation session** flashes nothing (D64).

When it starts and stops is `kyubi_core::taskbar`'s too.

Reason: tied to the notification, it needs no rule of its own for what
is worth an interruption.

### D832. How the badge and the flash reach each desktop (proposed)

GPUI 0.3.0 has `Window::request_attention` and nothing for a badge (read
in its source on 2026-12-23). On Windows it flashes title bar and button
once, on macOS the Dock icon bounces once, on X11 it sets the urgency
hint, and on Wayland it does nothing.

- **Windows.** The badge is an overlay icon on the window's taskbar
  button (`ITaskbarList3::SetOverlayIcon`), drawn by Kyubi at the
  window's scale: the number up to 9, then "9+", with the whole number
  as the text for screen readers. A taskbar set to small buttons shows
  none
  ([Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nf-shobjidl_core-itaskbarlist3-setoverlayicon),
  read 2026-12-23). It is set again when Explorer makes the button anew
  (`TaskbarButtonCreated`). The flash is `FlashWindowEx` on the taskbar
  button alone. Its `FLASHW_STOP` leaves the button as lit as it is at
  that moment, so a button may stay lit, after the messages were read on
  another device, until Kyubi is opened. Kyubi leaves it so: until
  2026-12-26 it took the light off by naming the active button to the
  taskbar (`ITaskbarList::ActivateTab`), and from then on a click on the
  button of a maximized window in front, any program's, gave the window
  its smaller size instead of minimizing it, until Explorer was
  restarted (B843). All of this was seen on Windows Server 2025, on
  2026-12-23 and 2026-12-26. These are calls of `kyubi-platform` (D35).
- **macOS.** The badge is the Dock tile's label and the flash is
  `requestUserAttention`. Whether the Dock shows the label of an app
  that asked for notifications without asking for badges is not known;
  it is to be tried once there is a signed app (`TODO.md`).
- **Linux.** Both go out as the `Update` signal of
  `com.canonical.Unity.LauncherEntry` on the session bus, with `count`,
  `count-visible` and `urgent`. Plasma's task manager and Dash to Dock,
  which is Ubuntu's dock, read it (both sources read 2026-12-23), on X11
  and Wayland. They hide the number while the desktop's own "do not
  disturb" is on, and drop it when Kyubi's connection ends. They draw no
  dot, so `dot` shows the number there. The signal names the desktop
  file, `kyubi.desktop`, and nothing is shown unless that file is
  installed. The windows take `kyubi` as their application ID, so that a
  dock joins them to it.
- **Other X11 desktops** also get the urgency hint, but GNOME does not:
  its shell answers it with a notification of its own, "Kyubi is ready",
  beside the message's. GPUI takes the hint back only when the window
  becomes active, so it stays when the messages are read on another
  device.
- **Without a window** the icon shows nothing and does not flash, though
  the process may still run: on macOS, or while the profiles stop.
- **Not reached.** GNOME without a dock has no taskbar. Wayland
  compositors other than Plasma and GNOME with a dock, such as Sway,
  would need GPUI to ask through `xdg-activation`, which it does not.
- **No new crate.** The D-Bus signal goes through the `zbus` that D636
  uses. `tiny-skia` and `skrifa`, which draw the number, are at the
  versions the lockfile holds already.

Reason: each is the way the desktop's own programs do it, and what a
desktop does not know it ignores.

### D840. Questions with a clear best answer are decided by recommendation (proposed; the owner may change any of them)

On 2026-12-23 the owner said that there were more open questions than
they could work through, and asked which ones needed them. Of the 151
questions without a final answer, 7 are theirs to decide, in five
decisions, and 8 become settings. For the others the document that
raised the question, or the way kyubi works today, already pointed to
one answer.

- **What was decided.** Those answers are written under their questions
  in [open-questions.md](open-questions.md), each beginning "Decided by
  recommendation, 2026-12-23, open to change". They were chosen without
  the owner and are not the owner's word. Code may depend on them as on
  a proposed record that is built.
- **What was left out.** An answer that would weaken a rule on privacy
  or safety, that cannot be undone or that costs money stays with the
  owner. Where that holds for one part of a question, its paragraph says
  "Still open for the user".
- **Changing one.** The owner's word is added under the question as
  "Answered by the user", with its date, and the code follows it. An
  answer that turns out to need more than its paragraph gets a record of
  its own.
- **Work that waited** for one of these questions no longer does. What
  had no item yet is in [TODO.md](../TODO.md), under "Work from
  questions decided by recommendation".

Reason: a question with one good answer costs the owner's attention and
holds up work, and a choice that can be changed later costs little when
it turns out wrong.

### D841. Received media is hostile, decoded in a locked-down process, and never on disk unencrypted (accepted; one process for the pictures of a profile superseded by D850 on 2026-12-25; the choices listed as proposed are proposed)

The owner set these rules on 2026-12-23, when they chose that videos
play inside kyubi ([Q354](open-questions.md#for-the-user)), for pictures
as well as for video. They are written out, with what the code does
today, in
[privacy-and-security.md](privacy-and-security.md#received-media).

- **All received media is hostile**, whoever sent it.
- **It is decoded only in a locked-down process**, sandboxed on Windows,
  Linux and macOS. Where that cannot be had, the file is not decoded
  (**proposed**).
- **One process decodes the pictures of one profile, and each video gets
  a fresh one.** They serve pictures, video, sound and any format added
  later. Message text stays in the main process.
- **Decoding runs on the CPU first.** Hardware decoding would let the
  graphics driver into the sandbox, so it needs its own record, with 4K
  playback on the CPU measured before it.
- **No decrypted or decoded byte reaches the disk unencrypted**, unless
  the user saves or opens the file. A picture handed to the operating
  system to be shown counts as written (**proposed**).
- **Only streaming may come before the check of the hash.** A mismatch
  stops playback with a warning, and nothing of a file that was not
  checked is kept, saved, opened or forwarded (the last part
  **proposed**).
- **The rules are held by proofs where a decision can be made over plain
  data, and by tests elsewhere**, as the owner asked. The table in
  privacy-and-security.md says which.
- **Until the process exists**, the four formats decoded in the main
  process stay there. No format and no decoder of received media is
  added outside the process.

This record does not choose the library, how each system locks the
process down, or whether D52's temporary file for pictures being sent
goes. The records of that work do.

Reason: decoders are where a crafted file does harm, and one that is
broken into should find nothing worth taking. A process sees whatever
else it decodes, hence one for each profile and each video. The cost is
small: on Linux in a cloud container on 2026-12-23, with a small test
program and no sandbox, a process started in 12 ms, and handing over a
640×640 preview took 0.35 ms, a 1080p frame 0.6 ms and a 4K frame (NV12)
2.3 ms. Windows and macOS were not measured. A decrypted file on disk
undoes the encryption of the account's stores.

### D842. Dependencies are weighed against a guideline, all the way down (accepted)

The owner's answer to [Q363](open-questions.md#for-the-user) on
2026-12-23. The guideline is in
[dependencies.md](dependencies.md#acceptance-rule).

- **It is a guideline.** Downloads, activity, maintainers, audits and
  unsafe code are evidence. Each dependency is judged on its own merits.
- **Kyubi does not write its own Matrix library, Matrix cryptography or
  UI toolkit.** It takes them with the unsafe and C code beneath them,
  prefers what is audited or widely used, and adds safety on top where
  it can.
- **A small crate that is little used, inactive or unaudited is likely
  better as kyubi's own verified code** (D15).
- **Every crate beneath a dependency is judged as well**, since an audit
  of a library does not cover what it pulls in. A crate inside another
  project's tree is replaced through that project first, and by a patch
  of kyubi's own only with a record.

Reason: a fixed bar would refuse libraries that kyubi cannot do without,
matrix-sdk and GPUI among them, and would let through a crate that
passes by numbers while a fault in it could do harm.

### D792. The data directory leaves the roaming folder by itself (accepted; the choices listed as proposed are proposed)

On Windows `<data>` was `AppData\Roaming\kyubi\data`, against the design
(bug B621), and a domain with roaming profiles copies that folder to a
server. It is `AppData\Local\kyubi\data` now. `<config>` stays where it
is and roams.

- **Kyubi moves existing data at its start**, before it opens anything.
  Nobody is asked: nothing changes for the user, and both folders are
  theirs.
- **Step by step, and never the only copy.** On one volume the folder is
  renamed. On two it is set aside as `data.moving`, copied to
  `data.partial` in the new place, flushed and compared byte by byte,
  given its name, and only then is what was set aside deleted. A start
  that is killed anywhere, or a power cut, leaves everything in one of
  these, and the next start goes on. What to do next is the verified
  core's (component 149); `kyubi`'s `data_move.rs` looks and does it.
- **What cannot be told stops the start; what cannot be moved does
  not.** Where a folder cannot be read, or the copy fails, kyubi says so
  and creates nothing: a new, empty folder would hide the data. Where
  some program has a file open in the old folder, kyubi uses it there
  for this run, says so, and tries again at the next start. The first
  time it says instead that an older kyubi may still run, and ends: the
  versions before D790 take no lock, and after an update that is the
  likeliest program.
- **Data that kyubi did not move is never deleted** *(proposed)*. An
  older version that runs later makes a new folder in the old place, and
  a folder set aside may stand beside a new one that is not its copy.
  Both stay, unused, and the status line names them at every start.
- **Under two locks**: D790's lock file in `Local\kyubi` until kyubi
  ends, and one in `Roaming\kyubi` while something moves, against a
  second computer with the same folder on a server.
- **The keys need nothing.** Entries of the Windows keyring do not name
  the folder and do not roam; `keys.enc` is in `<data>` and goes with
  it.
- **The first computer to start takes the data** *(proposed)*. Where two
  computers of one user share the roaming folder, the data go to the one
  that starts this version first, and the other then has none. With the
  keyring only the computer that made the data could ever open them, so
  that one is to start first; if the other did, its `Local\kyubi\data`
  goes back by hand. No release has had the old folder, so nothing is
  built for it.
- **Going back is by hand**: an older version looks in the old place and
  finds nothing there.

Reason: to go on using the old folder where there is one would leave the
users with the most to lose where they are, and two places for good. To
copy always, also on one volume, would double the data for a moment and
gain nothing over a rename, which is one step.

### D850. The decoding process: one program, confined by each system's own means, that proves it before it gets a byte (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for received pictures and video to be
decoded where a crafted file finds nothing worth taking, on Windows,
Linux and macOS (D841). This record says how, for every kind of media.
It supersedes D841 where that gives the pictures of one profile one
process.

- **Every file gets a new process**, pictures, video and sound alike,
  which ends with its answer. So a file that takes its process over
  finds no other file there, and none is blamed for what another did.
  Wiping a shared process between pictures was considered and cannot be
  relied on, since a decoder that was taken over can skip the wipe. A
  process of its own costs little: it has started, confined itself and
  proved it in 3.7 ms on Windows and 0.9 ms on Linux (medians of 100 on
  GitHub's runners, 2026-12-25; macOS was not measured).

- **A program of its own**, `kyubi-decoder`, stands beside `kyubi` as
  `kyubi-tor` does. It links the decoders, and neither the Matrix nor
  the interface's libraries. It has a pipe in and a pipe out and nothing
  else: no argument, variable or message names an account, a room or a
  file. Its error output goes nowhere.

- **What confines it** is in `kyubi-platform` (`confined.rs`), written
  against each system's own calls, with no new dependency:

  | System | Means |
  |---|---|
  | Windows | a token with every group turned off, no privilege and a restricting list with nobody on it, so no object with an access list admits it; the untrusted integrity level; a job of one process with a memory limit; no `win32k` calls, no child process, no new code, no library from elsewhere |
  | Linux | a `seccomp` list of 26 allowed system calls for all its threads, none of which takes a path or makes a descriptor, thread or process; no memory that is code; limits on memory, files and processor time |
  | macOS | a sandbox profile that denies everything; a limit on processor time. The system does not enforce one on memory |

  It is not built on user namespaces, which some distributions refuse,
  nor on Landlock, which has nothing left to refuse here.

- **It proves it.** Once confined, and before it reads anything, the
  process tries to read and make a file, open a socket, start a program,
  open the process that started it and make memory into code. It reports
  what worked. Only if nothing did does the core give the permit that a
  picture is handed over under ([verification.md](verification.md),
  component 153), and a permit is good for one file. In a process that
  has threads, they run before it is confined, since a system may refuse
  what the C library does at a thread's start (B860).

- **It ends with kyubi.** On Windows the job ends it. On Linux and macOS
  a process that waits sees its pipe close, and one that computes for
  ever is ended after 30 seconds of the processor's time. A fault ends
  it at once: the system's own handling is put back before it is
  confined, since `seccomp` refuses Rust's handler what it needs (B861).
  What is accepted: a process that was taken over can sleep on after
  kyubi has ended, and still reaches nothing.

- **One process starts at a time** in all of kyubi
  (`kyubi_platform::starting`). Windows gives a child every handle that
  is marked for inheriting at that moment, and `kyubi-tor` could get the
  pipe of a decoding process (B863).

- **What it answers is hostile too.** An answer is a size and pixels,
  never a file that something else would decode. The core says which
  sizes may answer which question before a byte of the pixels is read,
  and anything else ends the process.

- **When it ends or takes too long**, the file is asked for once more,
  in a new process, and after that refused. Once more, since a process
  can also be ended from outside, for want of memory for example.

- **Starts that fail wait longer each time** (**proposed**: 1 second,
  doubled up to 64). Up to four starts may overlap, and they are counted
  in the order they end. A start failed when the process gave no permit:
  it did not run, did not report in time, spoke another version of the
  messages, or was not confined. One that got its permit and ended later
  is no failed start and brings no wait. Otherwise the hostile files of
  one sender would hold up every picture. The price is that an
  installation whose decoder dies on every file starts it up to twice
  for each picture.

- **Pictures**: at most three processes work at once, and up to three
  unused ones wait ready, confined and judged. All accounts share them,
  over the profiles too: a process has no account and ends with its one
  file, so nothing passes from one account to another through it. Each
  may hold 768 MiB (**proposed**), which a photo of 50 megapixels fits
  in, turned and with a colour profile. An avatar or thumbnail may take
  8 seconds and any other picture 15 (**proposed**).

- **One account's pictures hold up no other's requests** (D134). An
  account has at most two of the three processes, and it asks its server
  for the next file without waiting for the last one to be decoded, up
  to eight previews in memory. What is accepted: pictures of several
  accounts that each take the whole time make another account's appear
  later on the screen. Its server sees nothing of that until eight of
  its previews wait.

- **Nothing else in kyubi decodes received files.** `clippy.toml`
  refuses the functions that do, and each other place that calls one
  names whose bytes it reads. One such place reads a received file all
  the same: what a file gives away (D580) is still read in the main
  process, by kyubi's own walk over its parts and two metadata crates,
  until [TODO.md](../TODO.md)'s item moves it.

- **Video and sound**: the same confinement, with the library that D851
  chooses.

- **A picture the user sends** is still decoded in the main process: it
  is their own file, and the metadata step reads far more of it than its
  pixels. HEIC and AVIF would go through the user's own ffmpeg (D637),
  which no build runs yet; they should move to the library of D851,
  which reads from memory (**proposed**).

Reason: the owner wants to play files from people they do not trust, and
no decoder is free of faults. Asking the process itself, each time, is
the only check that also covers a system kyubi was never tested on.
Chromium confines its renderers by the same means on
[Windows](https://chromium.googlesource.com/chromium/src/+/main/docs/design/sandbox.md)
and
[macOS](https://chromium.googlesource.com/chromium/src/+/HEAD/sandbox/mac/seatbelt_sandbox_design.md)
(read 2026-12-23); a new dependency would add code to the one place that
has to be small.

### D851. Videos and sounds play through FFmpeg's libraries, built into a program of its own (accepted; the choices listed as proposed are proposed)

The owner chose FFmpeg's libraries over libmpv on 2026-12-25, after both
had played the same files in the confined process of D850. The
measurements, and how the player is to work, are in
[plans/video-playback.md](plans/video-playback.md). It completes the
answer to [Q354](open-questions.md#for-the-user).

- **FFmpeg comes with kyubi**, and nothing has to be installed. Kyubi
  looks for no ffmpeg on the system to play a file.
- **It is built from source**, named by version and hash, linked into
  the program, and without network, protocols, devices, encoders and
  hardware decoding (**proposed**). Linked in, it runs on Windows with
  every protection of D850 on (tried on 2026-12-25).
- **It stands in a program of its own**, `kyubi-player` (**proposed**),
  so that the decoder of pictures keeps to Rust.
- **Each video or sound gets a new process**, which asks kyubi for the
  bytes it wants and gives back pictures and samples. It opens no file
  and no address.

Reason: libmpv reads files with FFmpeg too, so both play the same ones.
But the ready-made libmpv for Windows runs only with three of the
protections off, it hands its sound to no other program without a patch,
and its renderer for a computer without a graphics card dropped frames
at 60 a second. The price is that the clock, the queues and later the
subtitles are kyubi's own work.

### D860. The easiest digits choose tabs, and each list has keys to step through it (accepted; the choices listed as proposed are proposed)

The owner wrote on 2026-12-23 that in use they open tabs for what they
care about and reach for `alt` and a digit to switch between them, not
to open rooms from the navigator as D119 has it, and asked whether `cmd`
and a digit would be better on macOS. This supersedes D119's chords for
rooms (`P-1` … `P-9`), tabs (`secondary-shift-1` … `secondary-shift-9`)
and, on macOS, spaces (`cmd-1` … `cmd-9`).

| | Windows and Linux | macOS |
|---|---|---|
| Tabs of the group, n-th | `alt-1` … `alt-9` | `cmd-1` … `cmd-9` |
| … previous / next | `ctrl-pageup` / `ctrl-pagedown` | `cmd-pageup` / `cmd-pagedown` |
| Spaces of the strip, n-th | `ctrl-1` … `ctrl-9` | `ctrl-1` … `ctrl-9` |
| … previous / next | `alt-pageup` / `alt-pagedown` | `cmd-alt-pageup` / `cmd-alt-pagedown` |
| Rooms the navigator lists, n-th | `alt-shift-1` … `alt-shift-9` | `ctrl-alt-1` … `ctrl-alt-9` |
| … previous / next | `alt-shift-pageup` / `alt-shift-pagedown` | `cmd-alt-shift-pageup` / `cmd-alt-shift-pagedown` |
| Messages, previous / next | `ctrl-up` / `ctrl-down` | `ctrl-alt-up` / `ctrl-alt-down` |

- **Asked for:** the tabs' keys on Windows and Linux; keys of both kinds
  for rooms and spaces, in some combination of modifiers; and `ctrl`
  with an arrow doing what `escape` and then `k` or `j` do.
- **Every preset has the keys of tabs and messages.** They take nothing
  from `standard` on Windows and Linux. On macOS it has the tab groups
  on `cmd` and a digit, so it takes `ctrl-alt-1` … `ctrl-alt-9` for the
  tabs there. The keys of rooms and spaces are the `kyubi` preset's.
- **Proposed: `cmd` and a digit for tabs on macOS, and `ctrl` for spaces
  on every system,** so that no digit chord chooses a tab on one system
  and a space on another. Safari has its tabs on `cmd` and a digit
  ([Apple](https://support.apple.com/en-au/guide/safari/cpsh003/mac)).
  macOS can switch desktops by `ctrl` and a digit, which two guides say
  is off until the user turns it on
  ([DeskStag](https://deskstag.com/blog/mac-desktops-shortcut),
  [SpaceJump](https://www.getspacejump.com/guides/macos-27-spaces-shortcuts-not-working));
  [Apple's page](https://support.apple.com/guide/mac-help/work-in-multiple-spaces-mh14112/mac)
  states no default. Whoever has it on gives the spaces other keys.
- **Proposed: `cmd` with the page keys on macOS.** A Mac laptop has them
  as `fn` with an arrow, and macOS tiles windows by `fn-ctrl` and
  `fn-ctrl-shift` with an arrow
  ([Apple](https://support.apple.com/guide/mac-help/mchl9674d0b0/mac)),
  so `ctrl` with a page key would not arrive. All of these pages were
  read on 2026-12-23, and none of the chords was tried on a Mac.
- **Proposed: a step goes from the room in view,** passes over
  subspaces, and stops at the first and last room. Where the navigator
  does not list the room in view, it starts at the end it comes from.
  Spaces step as `]` and `[` do in the navigator, over the pinned tabs
  too, and tabs wrap, as `ctrl-tab` does.
- **Proposed: from the navigator the tab keys act on the group its rooms
  open in,** and go there. The navigator is alone in its dock (D94), so
  they had nothing to choose among there.
- **Proposed: `ctrl` with an arrow takes nothing back** (where it goes
  from the composer: D863). `escape` first clears a reply or cancels an
  edit; the arrows leave both, and the draft, waiting in the composer.
  On macOS Mission Control has `ctrl-up` and `ctrl-down`, so D119's
  panel modifier takes their place.
- **Not `ctrl-alt` with a digit on Windows or Linux,** which the owner
  named among the combinations: on Windows it is `AltGr` (D119).
- **Shifted digits** now choose rooms, on Windows and Linux alone, so
  what [Q344](open-questions.md#for-the-user) leaves open on layouts
  other than the US one no longer touches tabs, nor macOS. On a layout
  that types its digits with `shift`, `alt-1` and `alt-shift-1` are one
  keystroke on Windows, and it chooses the tab.

Reason: the owner's choice, after using the app. The keys that are
easiest to reach go to what is switched most.

### D861. While a modifier is held, everything on screen with a key for it shows that key (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for the keys to show up while a modifier
is held, after a delay that can be set, with an off switch of its own so
that a delay of zero means at once; and for everything on screen that
has a binding with that modifier, not the numbered lists alone. Holding
`alt` puts `b` on the bottom dock's button and `1` to `9` on the tabs.
The marks are **key badges**: hint mode (D122) labels what can be
pressed with letters of its own and takes the keys, and a badge shows
the binding there is and takes nothing.

- **Any control whose tooltip names a key has a badge** (D170), with no
  further work: both are given by one call. The tabs, spaces and rooms
  that a digit chooses (D860) have one too. The key is read from the
  keymap in force where the focus is, so a rebound key shows as rebound,
  and a key that would act elsewhere, on another panel or behind a
  dialog, shows nothing.
- **The keys that need `shift` as well** show dimmer, with `⇧` before
  the key, on what has no key with the held modifiers alone. The owner
  asked whether they should; the coordinator proposed this answer.
  Holding `shift` too makes them bright and takes the others away.
- **Proposed: `shift` alone shows nothing,** since it is held to type
  capitals and to select.
- **Proposed: a key or a mouse button pressed with the modifier ends
  it** until the modifiers are let go, so that `ctrl-c` shows nothing,
  and the badges go once one of them was used. A window that is not the
  active one shows none, so `alt-tab` leaves none behind.
- **The settings** are `keyboard.key_badges`, on by default, and
  `keyboard.key_badges_delay_ms`, proposed as 500 and at most 5000.
- **What shows is the core's** (component 154): from the held modifiers
  and an element's bindings which badge it has, and from what the window
  hears when badges are on screen.

Reason: the owner's choice. Keys that are only written in tooltips and
the palette are learnt one at a time; these are read off the screen at
the moment of need.

### D862. `alt` with the wheel scrolls faster, `secondary` with it zooms the interface (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-23 for `alt` with scrolling to scroll faster
and `ctrl` with it to zoom, and chose that it always zooms the
interface: over the image viewer too, where the wheel alone keeps
zooming the image.

- **`secondary` and a scroll** do what `secondary-+` and `secondary--`
  do (D170), a step for each notch of a wheel, wherever the pointer is.
  That is `cmd` on macOS, as for the keys.
- **`alt` and a scroll** go `mouse.fast_scroll` times as far in whatever
  is under the pointer. Proposed: 5 times, which is what VS Code's
  `editor.fastScrollSensitivity` has by default. A factor of 1 turns it
  off. With `shift` as well it goes sideways, as without `alt`.
- **Proposed: `mouse.wheel_zoom`** turns the zoom off, for who keeps
  `ctrl` pressed while scrolling and does not mean it.
- **Proposed: a touchpad zooms a step for every 60 pixels,** the image
  viewer's own measure. A zoom that followed the fingers would write the
  settings file at each of them.
- **The keys that do the same** are those of the zoom, and the page
  keys, `ctrl-d` and `ctrl-u` for going far (D25).
- A scroll with a modifier held counts as a use of it, so it brings no
  key badges (D861).

Reason: the owner's choice, and what browsers and editors do.

### D863. The composer is left for the newest message, not for the one selected before (accepted; the choices listed as proposed are proposed)

The owner found on 2026-12-23 that `escape` and then `k` goes on from
where the selection was left, which may be pages up, while most answers
are to one of the latest messages. They asked that `ctrl-up` from the
composer (D860) always go to the most recent message.

- **`ctrl-up` from the composer selects the newest message and shows
  it,** wherever the messages are scrolled to. `ctrl-down` does the same
  there. Among the messages both move by one.
- **Proposed: `escape` selects the newest message on screen and scrolls
  nothing.** At the end of the messages that is the newest of all, and
  scrolled up it is one the user is looking at.
- **Proposed: `g b` goes back** to the message that was selected before
  (`timeline::ReturnToRow`), and pressed again to where it came from.
  `g g` and `shift-g` remember the message they leave too. It leads up
  again to a place that was left for the end. The Back of
  [D521](#decision-records) (`alt-left`) leads the other way, down from
  a message that was jumped up to, and forgets its places at the end, so
  the two stay apart.
- **The selection stays where it is** when another panel or tab takes
  the keys and gives them back to the messages.
- A quote, a reply and an edit hold their message themselves and do not
  follow the selection.
- Threads do the same, and so does `k` on the first line in Vim's Normal
  mode (D561), which goes where `ctrl-up` does.

Where the selection goes is the core's answer as before (component 36):
from no selection `Prev` goes to the newest row on screen (TL-18), and
`Newest` to the last (TL-6).

Reason: the owner's choice for `ctrl-up`. For `escape`, a selection that
jumps out of sight is what they called annoying, and one that scrolls
away from what is being read would be as well.

### D880. A theme is a directory, and the user's own values win over it (accepted; the names of the settings are proposed)

The owner's request and answer of 2026-12-25. It replaces the form of
theme files that [runtime-theming.md](plans/runtime-theming.md) proposed
until then: one file for one mode, chosen by `light_theme` and
`dark_theme`.

- **A theme is a directory** `<config>/themes/<id>/` with one
  `theme.toml`, `theme.jsonc` or `theme.yaml`, and the files it brings,
  such as fonts, icons and images. A generated JSON Schema gives
  completion and marks mistakes.
- **One theme holds four colour schemes**: `light`, `dark`,
  `light_high_contrast` and `dark_high_contrast`. `appearance.mode` and
  `appearance.contrast` choose among them as before (D400).
- **Each value is looked up on its own**: first the user's own value
  (`appearance.custom`), then the theme that part is taken from
  (`appearance.from`), then the chosen theme (`appearance.theme`), and
  last Kyubi's own theme, which has every value. A theme may extend
  another (D881).
- **Mode, contrast and zoom are the user's alone.** No theme sets them.
- **Saving a bundled theme writes a copy** with the same id in the
  user's directory. It holds what the user changed and extends the
  bundled theme, and is used in its place.
- **Kyubi's own colours are a theme like the others**, in the same
  format, and are bundled in the program.

Reason: the owner wants one theme to give the whole look, in light and
dark, and to mix parts of several. Looking up single values makes a
small theme possible, and lets a corrected bundled theme reach a user
who changed one colour of it.

### D881. How the themes that give a value are found (accepted)

- **An id names the user's own theme before the bundled one.** Only
  inside the user's own theme `x` does `extends = "x"` name the bundled
  `x`, since a theme cannot extend itself.
- **A theme extends at most one other, and a chain has at most eight
  themes.** At a missing theme, a circle or a ninth theme the chain
  stops. What was found up to there is used, and the user is told.
- **The order of the themes** for a part is: the theme it is taken from,
  with what that extends; then the chosen theme, with what that extends;
  then Kyubi's bundled theme. A theme that comes up twice counts where
  it comes first.
- **For each value the first theme that sets it wins.**

Reason: every answer is a whole look, whatever is wrong with a file, so
a mistake in a theme never leaves a window without colours. Eight is
more than any theme needs, and keeps reading them bounded.

### D882. A theme is a stranger's file and is held within limits (accepted)

- **No code, no shaders and no network.** A theme holds values and
  files. A web address in it is an error, and a path in it stays inside
  its directory.
- **The colours of security marks are Kyubi's.** A lock, a shield, a key
  and a warning about encryption take their icon and their colour from
  Kyubi's own theme in the same scheme. Where that colour lacks contrast
  on the theme's surfaces, the core moves it towards white or black
  until it has it (D883).
- **Matrix identifiers keep Kyubi's code face** (D123) unless the user
  chooses another. A theme cannot.
- **Sizes and opacities have bounds**, and images and fonts a theme
  brings are read only in the locked-down process (D841).

Reason: themes are passed around in chat rooms. One that hides an
unencrypted room, or that draws two different user IDs alike, would be
an attack that looks like a taste.

### D883. A colour is made readable by mixing in white or black (accepted)

Where Kyubi has to change a colour so that it can be read, the core
mixes white or black into it, in steps of 1/255 in sRGB, and takes the
fewest steps that give it the contrast asked for on every surface it is
drawn on. With as many steps either way it takes white. A colour that
has the contrast is not changed. Where neither way reaches it, the
answer says so, and the caller draws the theme's text colour instead.

It is used for the security marks (D882), and later for the system's
accent colour, for high-contrast schemes a theme leaves out and for the
theme editor's "Fix it".

Reason: mixing in white or black keeps the HSV hue but for rounding, so
a red stays a red, and needs only whole numbers, so it can be proved.

### D884. See-through windows are for themes that ask for them (accepted; which parts and when superseded by D1008)

- **A theme names an effect, not a system's feature**: `solid`,
  `wallpaper` (Mica), `blur` (acrylic, the blur of macOS and of Wayland)
  or `glass` (Liquid Glass, later). Each system draws the nearest it
  has, and a solid window where it has none.
- **No bundled theme but those made to show it is see-through**, since
  `gpui` 0.3.0 turns subpixel text off for the whole of a window that is
  not opaque (`should_use_subpixel_rendering` in its `src/window.rs`,
  read 2026-12-25).
- **Only the window bar, the navigator and the status bar are
  see-through**, and the window is solid in high contrast and where the
  system's transparency is off. How much of the theme's colour covers
  what is behind them is D1000's.

Reason: messages have to be read, and what lies behind a window is never
under a theme's control.

### D885. Security marks are no values of a theme, and Kyubi's theme is always the last (accepted)

Settles Q1170 and Q1171, which came up with the spec of the lookup, and
fills in D881 to D883.

- **A mark's colour cannot be set.** The colours of the security marks
  (safe, careful, broken) are not among the values that a theme or
  `appearance.custom` holds. They are `success`, `warning` and `danger`
  of Kyubi's bundled theme in the same scheme, whatever the interface
  uses for those. A theme's own `danger` still colours an ordinary
  error.
- **A mark is made readable on the one surface it is drawn on**, at
  4.5:1, which one of white and black always has on a single surface. In
  high contrast it is made to have 7:1, or where no mix has that, 4.5:1.
  So a mark always has a colour, and never needs D883's way out.
- **Over several surfaces it takes one colour that serves them all**,
  such as a row's icon that can lie on the hovered and the chosen row.
  Where no colour does, the mark gets a small ground of its own in the
  row's surface and is made readable on that.
- **A mark is told by its icon and its words, never by colour alone.**
  On a mid-grey surface the three marks can be moved so far towards
  white or black that they look the same.
- **Kyubi's bundled theme is found by the core**, by its name among the
  bundled themes. A folder that calls itself `kyubi` is the user's own
  theme of that name and never counts as the last one.
- **A theme that extends another brings all of it.** Where a part is
  taken from a theme that extends `kyubi`, Kyubi's values come before
  the chosen theme's (D881). A theme that means no more than "the rest
  is Kyubi's" therefore extends nothing. The bundled themes do so.

Reason: which values a theme may not touch is safest as values it has no
name for, and a lock that a badly chosen surface can hide is the attack
that D882 rules out.

### D886. What a theme says of shape is a value for a setting (accepted; the choices listed as proposed are proposed)

Fills in D880 for everything in a theme that is not a colour.

- **A theme gives settings, from a fixed list.** `[shape]` holds
  `corners`, `spacing`, `gaps`, `lines`, `shadows`, `raised` and
  `focus_border`, `[fonts]` holds `interface` and `code`, and `[icons]`
  holds `lines` and `emoji`. Each stands for one setting under
  `appearance` (`kyubi_settings::theme::Given`). No other setting can be
  named, so a theme never touches the network, privacy, notifications or
  keys.
- **The theme's value takes the place of the default.** Every layer of
  settings lies above it: the user's files, the session and a policy.
  The settings editor says "From the theme" beside such a value, and
  resetting the setting goes back to it.
- **The bounds are the setting's own.** One check serves both, so a
  theme can set nothing that the user could not.
- **Per part, from another theme**: `appearance.from.shape`, `.fonts`
  and `.icons`, beside the colours'.
- **Spacing changes heights alone** (**proposed**), from 70% to 150%.
  Widths stay, so that a name isn't cut because of a theme.
- **Gaps turn panels into cards** (**proposed**): each group of tabs and
  each dock has its own corners, and the gap is the divider that is
  dragged. A maximized window has no gap at the screen's edges, where a
  pointer finds things without aiming (D812).
- **Pictures keep telling people from rooms** (**proposed**). People are
  round in every theme. A room's corners follow the theme up to 30% of
  its size, so that it never looks like a person.

Reason: a user who wants less rounding shouldn't have to know whether
the default or the theme rounds, and a second kind of value would need
its own files, editor and rules for who wins.

### D887. The icons a theme brings are read by Kyubi and written anew (accepted)

- **`icons/<name>.svg`** in the theme's directory takes the place of the
  bundled icon of that name. The names are those of the files in
  `crates/kyubi-ui/assets/icons`, such as `search`.
- **Kyubi reads the file itself** and hands on an SVG that it wrote from
  what it read: lines, circles, rectangles, paths and groups, their
  widths and opacities. Anything else refuses the icon, among it styles,
  text, links to files or addresses, transforms, entities and exponents.
  A file has at most 16 KiB, 64 shapes and 4,000 numbers, none above
  4,096. The library that draws SVG therefore never sees a stranger's
  text, which is what D930 found it unfit for.
- **One colour.** An icon takes the colour of the text it stands with,
  as Lucide's do, and its lines follow `appearance.icon_stroke`.
- **The marks stay Kyubi's** (D885): the lock, the shield, the key and
  Kyubi's own mark can't be replaced. A theme that tries is told so.

Reason: an icon needs a small, plain part of SVG, small enough to read
strictly in the main process. Received pictures still go to the
locked-down one (D841).

### D888. Fonts are chosen by name, and identifiers keep Kyubi's face (accepted; the choices listed as proposed are proposed; the point on identifiers superseded by D1009)

- **`appearance.fonts.interface` and `.code`** name a family that Kyubi
  brings or the system has, however it is cased. Code is that in
  messages and in text files.
- **A font that isn't there is named** in the status bar, and Kyubi's
  own stands in for it. A name that is on one system and not on another
  is ordinary for a theme that is shared.
- **Matrix identifiers, keys and times keep Kyubi's own face** (D123),
  whatever either setting says. This narrows D882, which let the user
  change it: one that draws two IDs alike is a trap for the user too.
- **Font files that a theme brings wait** for the locked-down process
  (D850), which has to clean them first.
- **A list of more than 12 values has a field to find one** in the
  settings editor (**proposed**). A system has hundreds of fonts. The
  matches are ordered as every search orders them (D551).

Reason: a font by name is one the user installed, so it needs no new
trust, and it covers most of what is asked of a theme or a reader with
dyslexia.

### D889. The theme editor draws a draft, and saving writes the user's own theme (accepted; the choices listed as proposed are proposed)

- **A change is a draft.** It is drawn at once in the whole window, over
  the user's own values too, and is in no file until it is saved. It
  outlives the panel, and not the window. It stays while another theme
  is chosen, and is marked as changed there.
- **Saving writes into the theme that the part comes from.** For a theme
  that comes with Kyubi this makes the user's own one of the same name,
  which extends it, holds only what was changed and is used in its place
  (D880). For the user's own it changes those lines alone and leaves the
  comments and the order of the file. "Save as a new theme" extends
  instead, and uses the new theme.
- **The user's own setting for a saved value goes**, in the
  application's and the profile's file: it would win over the theme
  (D880) and hide what was just saved. Others stay. A value that the
  machine's policy or the environment holds can't be changed in the
  editor.
- **What no theme can say is saved at once**, as everywhere else: which
  theme is chosen, light or dark, the contrast, and which theme a part
  comes from.
- **Putting a copy aside** moves its folder to `themes/.aside`. Nothing
  the user made is deleted.
- **The editor stays readable.** It draws its own text and edges in
  colours made readable on its surfaces (D883), whatever is chosen.
- **A colour has three sliders** (**proposed**): lightness,
  colourfulness and hue in OKLCH, in which a step looks alike in every
  colour. A colour that the screen can't show becomes the nearest it
  can.
- **It opens in the right dock** (**proposed**), beside what it changes.
- **Pointing at a colour** (**proposed**) frames what is drawn in it and
  names it. The click reaches nothing else in the window.

Reason: a theme is judged by looking at one's own rooms, so changes have
to show at once, and trying must cost nothing. A copy that holds the
changes alone takes what Kyubi later mends in the original.

### D890. Kyubi keeps an encrypted index of messages, and fetches old ones once the user has said how far back (accepted; the choices listed as proposed are proposed)

The owner asked on 2026-12-25 for a fast search over all past messages,
encrypted rooms included, across the accounts of the active profile. The
plan with its measurements is
[plans/message-search-index.md](plans/message-search-index.md). This
replaces three points of [D360](#decision-records), as each step of the
plan is built. What D360 says about the homeserver's own search and
about avatars stands, as does all of [D361](#decision-records).

- **An index per account**, in a database encrypted page by page like
  the account's others (D630), under the same key and in the account's
  cache directory. It holds the text of messages, never media.
- **Old messages are fetched only after the user has answered** how far
  back. Kyubi asks once per profile, at the first search in it. The
  depth can be set for a profile, an account and a room, "off" included,
  which keeps nothing of a room.
- **Fetching is a task in the background tasks view**, one per account.
  It is paused, continued and cancelled there and nowhere else.
- **Accounts stay apart** (D11, D134). An index is filled by its own
  account alone. A search of several accounts asks each and puts the
  answers together on the way to the screen. Other profiles are never
  searched.
- **Deleted messages leave the index**, and an edited one is indexed as
  its latest edit has it.
- **The core decides** what is found, as before (component 103), and
  what the index holds (component 157). The index only proposes
  candidates.
- **Finding by meaning comes last**, runs on this computer, and is off
  until turned on. No cloud model is part of it (**proposed**).
- **Limits** on age and on disk space, the latter per profile, are
  settings (**proposed**).

Reason: a search over what happens to be loaded misses most of an
account's history, and reading every stored event for each search grows
with the account. An index that kyubi writes itself has none of the
faults that ruled out matrix-sdk's in D360: no room ID in a file name,
nothing fetched without being asked for, and parts of words are found in
every script.

### D891. The message index follows the event cache's writes, and a room whose write did not end is read again (accepted)

The first step of D890's plan, built on 2026-12-25. The index is a
second copy of what matrix-sdk's event cache holds, so it has to hear of
a message decrypted hours later, of an edit and of a deletion, and it
must not stay behind for good after a crash.

- **It wraps the store and not the timeline.** kyubi hands matrix-sdk an
  event-cache store that passes every call on and tells the index of the
  events written, through `save_event` and
  `handle_linked_chunk_updates`. matrix-sdk 0.20.1 writes a message
  again when its key arrives, so a room need not be open.
  matrix-sdk-base's trait for such a store is public and meant to be
  implemented.
- **What the event cache lets go of, the index keeps.** The event cache
  shortens a room's history whenever a sync leaves a gap, and forgets
  every room's when the account starts or stops ignoring somebody.
- **A deletion is followed itself**, not only what matrix-sdk makes of
  the deleted message: once the event cache has forgotten a message, it
  rewrites nothing when that message is deleted.
- **People the account ignores are not searched.** What they said before
  stays in the index, so that it is found again once they are no longer
  ignored.
- **A write is announced before it is made.** The room is marked in the
  index's own database, flushed to the disk, before the event cache
  writes, and the mark goes once the index holds what was written. At
  the next start a room that is still marked, or was never read whole,
  is read again from the event cache. One mark covers all writes of a
  room that are out at once. Where the index cannot be written to or
  opened, an empty file beside it, `messages.behind`, has every room
  read again at the next start.
- **The order does not matter.** What the index holds of an event is the
  most that was ever known of it, and a deleted one stays deleted
  (component 157), so rooms are read while new messages arrive.
- **A deleted message leaves no text**, nor do the edits of it: the
  tables and the words are overwritten as they are deleted
  (`secure_delete`, and FTS5's own `secure-delete`). FTS5 supports that
  only where it can read the text again, so the text is kept in a table
  and the words refer to it.
- **An index that is damaged, or that another version wrote, is deleted
  and made anew** from the event cache. It then lacks what only the
  index had kept, until old messages are fetched (the plan's third
  step). One that cannot be opened for another reason, such as a full
  disk, is left alone, and costs that run the search and nothing else.
- **A deletion in a stretch that was never fetched is not known**, as in
  the room's timeline. That ends with the plan's third step, which
  fetches gaps.
- **The senders' names are not in it.** `from:` compares with the names
  as the room has them when one searches, read from the account's store.

Two other ways were turned down. Reading what the event cache tells its
subscribers misses what is written while nobody listens. Comparing the
two copies at each start reads every message of the account each time.

### D892. A search can look through every account of the profile, and in one room, account or stretch of time (accepted; the choices listed as proposed are proposed)

The second step of D890's plan. The owner asked on 2026-12-25 for one
search over all accounts of the active profile, with a way to restrict
it to one.

- **Three scopes:** this room, this account and all accounts. The search
  opens in the scope of the key or button that opened it, and
  `search::ToggleScope` goes on to the next. Another profile's accounts
  are never searched, nor named (D134).
- **Each account searches its own index** and answers the window alone.
  No account learns what another one was asked or found, nothing is
  asked of a homeserver, and nothing new is stored. So all are asked at
  once: no server sees it.
- **A message that several accounts have stands once,** with the mark of
  each. It counts as one only where the accounts hold it alike: the same
  room, event, sender, time, text and kind of file. Where they differ,
  both are listed. Kyubi cannot tell which of two homeservers changed a
  message, and one account may not have an edit yet.
- **It opens as the search's own account** where that one has it, and
  otherwise as the first of the rail that has. A press on another
  account's mark, or `shift-a` before `enter`, opens it as that one
  (**proposed**; the person view does the same, D442).
- **An account that is paused or stopped is not searched,** and the
  search says how many are left out (**proposed**). One that is only
  offline is. Connecting one only to search would show on its
  homeserver.
- **The count is honest.** Each account lists its newest 200, and the
  newest 200 of all are shown. Where one found more and another found
  some too, a message may be counted twice, so the search then says "up
  to".
- **Four filters** beside D361's two. `account:` and `in:` narrow to the
  accounts and rooms one of whose names begins with what follows, each
  word of a name counting and the whole name without its spaces, as
  `from:` does. A room also goes by its main address. `before:` and
  `after:` take `2025`, `2025-03` or `2025-03-09`, in this computer's
  time zone, and leave out the year, month or day named, as
  [Slack's do](https://slack.green/en/blog/slack-search-operators)
  (tested there by its author, read 2026-12-26).
- **Filters alone are a search**: `in:garden before:2025` lists the
  newest messages of that room from before 2025. A date that cannot be
  read, and a filter with nothing after its colon, narrow nothing,
  because every one is half typed for a moment. The search says that it
  could not read a date.
- **The core decides** what the filters mean, which messages they leave
  in and how the accounts' lists are put together (component 103, MS-15
  to MS-21).

Reason: accounts of one profile may be linked by their use (D134), and
the user remembers a message, not the account that received it.
Interleaving the lists in the window keeps D11's rule that no account
handles another's data. A list for each account would show a shared
room's messages twice and hide which is the newest.

### D930. Received SVG pictures are drawn, whole, each in a decoding process with a short time limit; Mermaid stays code (accepted; the choices listed as proposed are proposed)

The owner chose on 2026-12-25 that kyubi draws SVG pictures that people
send, once the decoding process exists, and that a Mermaid diagram stays
the code it was sent as. The measurements are in
[the research of that day](research/2026-12-25-svg-and-mermaid.md).

- **Only the decoding process reads an SVG**
  ([D841](#decision-records)), a new process for each file, with resvg.
  It answers with pixels. Received bytes never reach GPUI's own SVG or
  image elements, which run in the main process and open local files
  that an SVG names.
- **An SVG reaches nothing outside itself.** Links to files and
  addresses are refused by kyubi's own resolver, and the process could
  not follow them. A picture embedded in the SVG is drawn.
- **No list of allowed elements** (**proposed**). Everyday files use
  styles, `use`, clip paths and text, and a list that keeps out every
  slow file would refuse many of them. What a hostile file can do is
  crash or hold up a process that has nothing but that file. This rests
  on each picture having a process of its own. If several come to share
  one, the list is needed.
- **Two seconds, once** (**proposed**). An SVG that takes longer, or
  whose process ends without an answer, is shown as a file, and is not
  tried again by itself, whatever other pictures get, since tiny files
  that never finish are easy to make. The slowest of 1,508 everyday
  files took 0.12 s at 1,024 px, and of 257 at 3,840 px 0.9 s.
- **At most 1 MiB, not compressed** (**proposed**). The largest everyday
  file had 452 kB.
- **Kyubi chooses the size in pixels**, from the space on screen and the
  shape the process reports, never from the size the file asks for. A
  larger view is drawn anew.
- **Text is drawn with kyubi's own fonts** (**proposed**), since the
  process can open no others. It can look different from what the sender
  saw.
- **Avatars are not covered.** One is drawn unasked, in many places, for
  everybody in a room, so SVG avatars would keep to a strict profile as
  well. That is for their own record.
- **Mermaid is not drawn.** The code stays readable and can be copied.
  mermaid.js needs a browser engine. The one Rust port that withstood
  hostile diagrams is ten months old, is released weekly, and made a
  test program of 27 MB with three kinds of diagram
  ([D842](#decision-records)).

Reason: an SVG picture is an ordinary thing to send, and today it is a
file that has to be opened in a browser, which runs its scripts. resvg
runs none. It does crash and hang on crafted files, so what makes it
safe is where it runs and for how long, not trust in it. Three of its
faults are reported (upstream wait `resvg-hostile-files`). Their fixes
will not loosen the limits, since resvg does not bound its own work.

### D950. A room's topic is shown whole from its header, with its formatting, and edited as Markdown (accepted as features; the choices listed as proposed are proposed)

The owner asked for both on 2026-12-25: a click on the topic in a room's
header shows it, and topics have formatting and are edited as Markdown.
They left open whether the click opens a popover or the room info in a
split.

- **A click opens a card** (**proposed**) over the messages, under the
  header, with the whole topic. Nothing moves, no panel opens and no
  split is made, so whoever only clicks stays in the one conversation
  (D200). `timeline::ShowTopic` (`space o d`, the panel's menu, the
  palette) opens and closes it as the click does. `escape`, its button
  and a press elsewhere close it. It leaves the keys with the messages
  and scrolls with `pagedown` and `pageup`. Its buttons lead to the room
  info (D362) and, where the account may change the topic, to the field
  that does.
- **Which form of the topic is shown** is the core's decision
  (`kyubi-core::topic`, properties TP-1 to TP-4). An `m.room.topic`
  event has the plain `topic` and, since Matrix 1.15, `m.topic`, a list
  of the same text in several forms
  ([Matrix 1.20](https://spec.matrix.org/v1.20/client-server-api/#mroomtopic),
  read 2026-12-25). A `topic` that is empty or white space alone is no
  topic, whatever `m.topic` holds. Otherwise the first form kyubi
  understands counts, which is plain text or HTML with text in it, and
  `topic` where there is none.
- **Formatting is a message's.** The same sanitizer and the same drawing
  as a message's: nothing is fetched, a custom emoji is its name, a
  spoiler is masked until it is pressed, and a link is asked about and
  opened as one in a message is. Headings are drawn at the size of the
  text and lists as lines of it, as the specification advises against
  topics that shout. The card has a largest height and scrolls.
- **The header stays one line** of text without formatting. The room
  info, the card and the Manage view (D471) draw the formatting. A
  room's row in a list, an invitation and a space's rooms keep the plain
  text, which is all the homeserver gives of rooms not joined.
- **Editing is Markdown, always** (**proposed**), in the Manage view and
  after `/topic`: `composer.markdown` is about messages. What is sent
  has the text as it was typed as `topic` and as the plain form, and the
  HTML form before that when there is formatting, as Element sends it.
  The field starts from the Markdown that gives the topic again; where
  no Markdown does, it says that saving a change drops the rest of the
  formatting.

Reason: a header shows the first words of a topic, and the rest was only
in the room info. A popover is what costs a newcomer least and what a
power user closes with one key; the click can lead to the room info
instead by changing one action.

### D980. Kyubi ships a table of which country and network an address belongs to (accepted; the choices listed as proposed are proposed)

2026-12-25, for the third part of the privacy dashboard
([plan](plans/privacy-dashboard.md)).

- **Nobody is asked.** An address that a homeserver saw is looked up in
  a table that comes with Kyubi. Asking a service on the web would tell
  it the address of each account, one after another from one computer
  (D11, D16), and fetching a table would tell a third party that this
  computer runs Kyubi.
- **The data** is `user-country` and `origin-asn` of
  [sapics/ip-location-db](https://github.com/sapics/ip-location-db),
  which are made from public routing data, geofeeds and measurements and
  dedicated to the public domain (PDDL 1.0, read 2026-12-25). Which
  networks sell hosting or a VPN comes from the hand-kept lists of
  networks in [X4BNet/lists_vpn](https://github.com/X4BNet/lists_vpn)
  (`input/datacenter/ASN.txt` and `input/vpn/ASN.txt`, MIT). The lists
  of addresses that project generates are left out, since they rest on
  data under CC BY-SA 4.0.
- **The form** is one compressed file of about 3 MB, made by a script
  from the published files and committed with their checksums and date.
  IPv6 is kept to its first 64 bits, the part that names a connection.
- **It ages** until the next release brings a newer one (**proposed**:
  no download of its own). The dashboard gives the table's date.
- **It is read when a line needs it**, off the interface's thread, and
  dropped again. Neither the address nor what was found is logged.

### D981. What the dashboard says about an address is what is known, no more (accepted; the choices listed as proposed are proposed)

- **One of six words for the kind of network**: the user's
  *home network* (D982); a *VPN network*; a *hosting network*;
  *no known VPN or hosting network*, which most often is a connection at
  home or of a phone; *not public*, for an address no line on the
  internet has, which a homeserver behind a proxy of its own reports;
  and *unknown*. The first that holds, in this order, except that an
  address that is not public is never anything else. Kyubi never says
  that an address is residential: the list of hosting networks is short,
  and a VPN may sell addresses of home connections.
- **For an account over Tor** the network is the exit's, which the line
  says, and only the home network means anything there.
- **The country, the network's name and its number are masked with the
  address** (**proposed**), against the plan and the mockup, which leave
  the country readable. For an account that connects directly they say
  where the user is and who sells them their connection, and D591 masks
  the whole address for that reason. The word for the kind stays.
- **The core decides** (`kyubi_core::address_facts`,
  [verification.md §167](verification.md#167-what-an-address-says)): it
  reads the table, any bytes in it, and gives the word.

### D982. A finding when the homeserver saw the user's home connection (accepted; the choices listed as proposed are proposed)

- **The user marks a network as their home network** with a button on an
  account's line, or `privacy::MarkHomeNetwork`, and takes the mark off
  the same way. What is kept is the network's number, with the profile's
  dismissals in the sealed `windows.enc` (D593), never an address; the
  dismissal of a finding has the network by a hash alone. A network is a
  whole provider, so a neighbour of the same provider counts too. Any
  account of the profile whose homeserver saw a marked network is a
  finding, whatever its route: it may have been seen before it was moved
  to Tor.
- **`privacy.expect_vpn`** (account scope, default off) says that an
  account is only to be seen through a VPN on this computer or a proxy.
  With it, *no known VPN or hosting network* is the same finding. It
  means nothing for an account over Tor, which fails closed (D6).
- **An address is judged by how the account connected when it was
  checked.** After a change of the connection the line says that the
  address is from before, and the finding stays until the next *Check*.
- **It is High**: it says where the user is to people outside. One
  finding for each account, with the date the homeserver gives, since
  the sighting may be older than the VPN. A new *Check* that sees
  another network takes it away.
- **A dismissal ends with the sighting.** When a later *Check* no longer
  gives the finding, its dismissal goes too, so that a VPN that drops a
  second time is told again, if a check in between saw it working. The
  same network in two checks after one another is one sighting, however
  far apart they are. This is stricter than D593, whose other findings
  stay dismissed until they get worse.
- **A finding is a sign, not proof.** An unknown network raises none.
  The finding's words say that a small or new VPN may be missing from
  the list.

### D983. A press on a hidden address shows it (accepted)

2026-12-26, amends D591, whose one button at the top of the dashboard
showed every address and went unseen.

- **The address says what it is**: "IP", ten dots and an eye, as a
  password field has. A press anywhere on it, or `v`, shows the address
  of that account alone, and the next one hides it. Its tooltip says why
  it is hidden: it tells roughly where the user is, to whoever sees the
  screen or a screenshot.
- **The addresses bound to an account** have the same behind "Show them"
  on their finding.
- **Every account's at once** is still there with several accounts:
  "Show all addresses", or `shift-v`.
- All are hidden again when the window loses the focus, as D591 says.

### D990. On Linux kyubi's memory is closed too, and a second process connects it to the message bus (accepted; supersedes the part of D632 on `kyubi` and dumpability)

D632 left `kyubi` dumpable, so that on a system without Yama's
`ptrace_scope` any program of the user could read its keys and messages
from its memory. The reason was the desktop portal, which has the file
dialogs and the system's dark mode and contrast: it opens
`/proc/<pid>/root` of its caller and refuses a call where it cannot. The
owner asked on 2026-12-26 whether that can be had all the same.

The process the portal looks at is the one that called `connect` on the
socket to the message bus, whoever uses the socket later (`SO_PEERCRED`,
[unix(7)](https://man7.org/linux/man-pages/man7/unix.7.html)). Tried
that day with xdg-desktop-portal 1.18.4 on Linux 6.18: a call from a
closed process is refused, and one from the same process over a socket
that another process had connected is answered.

- **`kyubi` closes its memory first thing**, as `kyubi-tor` does, and
  never opens it again. Whoever opened `/proc/<pid>/mem` earlier goes on
  reading there, so nothing may come before it (tried 2026-12-26).
- **The caller.** When the bus is first needed `kyubi` starts itself a
  second time with `--bus-caller`. That process connects to the user's
  bus, hands the socket over, closes its copy and waits. It holds no
  secret, its memory stays open, and nothing said on the bus passes
  through it. It ends when `kyubi` does, however that ends.
- **The portal's calls and the keyring's** go over that one connection.
  KeePassXC as the keyring reads `/proc/<pid>/exe` of whoever connected,
  to name the program that asks, and warns where it cannot (read in its
  source, 2026-12-26).
- **A missing caller is replaced.** The portal looks at the process when
  it first meets a connection, and again after its own restart. So each
  call of the portal first sees whether the caller is still there, and
  has a new one started where it is not, or where there was no bus
  before. A program that ends callers keeps the file dialogs away for as
  long as it does so, and never opens the memory.
- **Where no caller comes up,** a portal call fails like one without a
  portal, and the keyring is reached over a connection of kyubi's own:
  the keys matter more than the name in KeePassXC's question.
- **Two copied crates**, patched in by `[patch.crates-io]`, since
  neither can be given a connection: `ashpd`, whose calls GPUI makes
  too, without the portals nobody here uses, and
  `zbus-secret-service-keyring-store`.
- Development builds stay open, so that a debugger reaches them, and
  start no caller.

Checked on 2026-12-26 in a container, as a user without rights, with the
real portal and its GTK dialogs, gnome-keyring and an X server: another
program of the user is refused `/proc/<pid>/environ` of `kyubi`; a key
file is chosen in the portal's dialog, also right after the caller was
killed; dark and light follow the system while kyubi runs; keys go into
the keyring and come back; the screen reader's tree is there; the
restart that sets a passphrase works; the caller is gone after `kyubi`.
The caller answers after 12 to 14 ms, in a development build, and has
about 12 MB of memory of its own. Not tried: GNOME, KDE and KeePassXC as
they run on a real desktop.

Not closed by this: a program of the user that starts kyubi itself,
changes its files, or gets hold of the process in the moment between its
start and its first instruction; one that reads the keyring; and root.

Reason: the owner's question. The memory of a running kyubi holds every
key that the rest of the at-rest plan protects.

### D1000. How see-through a part of the window is, is decided by what has to be read on it (accepted; the choices listed as proposed are proposed; its limits superseded by D1008)

Fills in D884 and settles Q1172.

- **Text is read whatever is behind the window.** Text, secondary text,
  links and errors keep 4.5:1 on the window bar, the navigator and the
  status bar over every colour that can be behind them, and not only
  over black and white: a grey can hide what both of those show. Where
  the wanted opacity is too low for that, more of the theme's colour
  covers what is behind, up to all of it. That is the core's answer
  (component 171, `kyubi_core::see_through`). In Kyubi's own colours at
  least 83 to 93 percent are covered.
- **The user can turn that off** with `appearance.window.keep_readable`,
  and then the opacity is what they or the theme say, from 30 percent. A
  theme can't turn it off.
- **A security mark is readable either way.** It takes the nearest
  colour that has 4.5:1 there over everything that can be behind it, and
  where there is none, a small solid ground of its own (D885). So a mark
  is never the reason that a window is solid.
- **`wallpaper` becomes the blur where the system has no Mica**, `blur`
  and `glass` never become Mica, and all of them become solid where the
  system draws none. The window is also solid in high contrast and where
  the system's transparency is off or can't be read. Linux has no such
  setting, so there the theme or the user decides.
- **With gaps between panels only the two bars are see-through**
  (**proposed**). The gap's colour covers the corners of the panels
  (D886), which only works in one solid colour.
- **A dock that lies over the centre is solid**, the navigator in it
  too, or the messages under it would show through.

Reason: the desktop behind a window is the one surface that neither the
theme nor Kyubi knows, so what is promised about it has to hold for
every colour.

### D1001. The system's accent colour is a choice, and is made readable (accepted; in high contrast superseded by D1008)

- **`appearance.window.system_accent`, which a theme can give, takes the
  accent colour of the system's settings**: `UISettings` on Windows,
  `controlAccentColor` on macOS and the settings portal on Linux. Off by
  default. Where the system has none, the theme's stays.
- **It colours the accent, the focus ring and links**, each as the
  nearest colour that has 3:1, for links 4.5:1, on all four surfaces.
  Text on the accent is made readable in turn. Where that can't be done
  the theme's accent stays.
- **The user's own accent colour wins over it**, in `appearance.custom`
  and in the theme editor. High contrast keeps the scheme's own.
- **The colour leaves the computer nowhere**: it is no part of a log
  line or a report.

Reason: it is the one colour a user has already chosen for everything on
their computer, and it was never chosen to be read on Kyubi's surfaces.

### D1002. A grain lies under the content and gives way to the text (accepted; the choices listed as proposed are proposed; its limits superseded by D1008)

- **`appearance.window.grain`, which a theme can give, is a fine noise**
  of black and white specks on a panel's surface, from 0 to 20 percent
  strong. It lies under what is in the panel: never on pictures, text or
  marks.
- **To the core a grain is a colour that shows through the surface**
  (D1000), so with `keep_readable` it is never so strong that a speck
  hides text. High contrast has none.
- **Kyubi makes it itself**, as one tile of 256 by 256 device pixels
  that is laid out on one grid for the whole window (**proposed**). A
  theme brings no picture for it.

Reason: `gpui` 0.3.0 draws neither noise nor tiles, and a tile that is
always the same costs a few quads a frame.

### D1003. A high-contrast scheme that a theme leaves out is made from its ordinary one (accepted; the shares and the marks of rows are proposed)

- **Which value counts** stays as in D881: the user's own, then the
  high-contrast schemes of the theme and of what it extends. Where one
  of those themes sets the ordinary scheme of the same brightness, a
  value that no high-contrast scheme of theirs has comes from that one,
  made stronger. Otherwise it comes from Kyubi's own high-contrast
  scheme.
- **The whole ordinary scheme is made stronger at once**, with Kyubi's
  ordinary values where the themes set none, so that all of it fits
  together.
- **Made stronger** means: every ground is mixed two thirds of the way
  to white in a light scheme and to black in a dark one (**proposed**).
  Text and names are then moved by the fewest steps to 7:1 on every
  ground, the lines of controls to 4.5:1, and so are the text of what is
  unavailable and the lines between rows. What is filled with a colour
  has 7:1 on every ground, and its text 7:1 on it. A theme's hues stay
  where they were.
- **Rows are marked anew** (**proposed**). Two grounds come closer
  together by that mix. So what goes into it is not the theme's ground
  of a selected row but the middle between its surface and its accent
  colour, for a mention between surface and warning, and for a row under
  the pointer, an unread badge and a hidden spoiler between surface and
  border. In the bundled themes a selected row then has 1.15:1 to 1.44:1
  to its surface, about what Kyubi's own high-contrast schemes have.
  Taking the accent whole would mark rows more strongly, but would push
  all text so far that text and muted text become one colour and red
  turns pink.
- **It always works**, whatever colours the theme has, which the core
  proves (component 172). So no theme can leave someone who needs
  contrast without it, and a theme's author has to write two schemes
  instead of four. A high-contrast scheme that a theme has only in part
  is its author's to check, as is a colour of the user's own; what falls
  short of 4.5:1 is named, as in any scheme (BC-1).

Reason: until now a theme without such a scheme lost all of its look
where the system asks for contrast. WCAG 2.2's 7:1 (SC 1.4.6) is what
Kyubi's own high-contrast schemes hold (D400).

### D1004. A picture lies behind the whole window, and its own shades decide what covers it (accepted; the choices listed as proposed are proposed; its limits superseded by D1008)

- **`appearance.window.picture` is a picture behind everything**: the
  window bar, the navigator, the panels with their messages, the gaps
  between them and the status bar. A theme gives the name of a file in
  its `images/` folder, the user the path of a file of theirs. Empty is
  the theme's picture, `none` is no picture. Fields, cards, code, rows
  that are marked and everything that opens over the window stay solid.
- **`appearance.window.picture_fit`** says whether it fills the window,
  cut where it is too long (`fill`), or is repeated at its own size
  (`tile`): a pixel of it is one at 100 % display scale.
- **The theme's colours cover it as they cover what is behind a window**
  (D1000), by the same opacity, and more where text would not be read.
  But a picture is known, and the desktop is not. So the core is told
  the darkest and the lightest shade it has in each channel, and covers
  no more than those need. A faint pattern close to the theme's surface
  is drawn as it was made, and a photo is toned down.
- **Names count too** where a picture is, in every colour a name can
  have, because names stand on it in the messages.
- **A window with a picture is solid.** The picture hides what is behind
  it, so nothing is asked of the system. A picture counts as drawn only
  once its shades are known. While it is being decoded, and where it
  can't be, the window is what it would be without one, see-through if
  the theme or the user asks for that.
- **There is no grain on it** (**proposed**). Who wants both draws it
  into the picture. High contrast has neither.
- **It is a received file** (D841). Only the locked-down process decodes
  it (D850), to at most 2560 pixels on its longer side. A file of more
  than 32 MiB is refused. Until it is decoded, and where it can't be,
  the window is drawn without it. A theme's picture is found by the
  rules for its icons (D887): a plain name, inside the theme's folder
  and no link out of it.
- **Saving it in the editor copies it** into the user's own theme as
  `images/background`, with the ending of its kind and not its old name,
  so a theme that is passed on doesn't tell what the file was called or
  where it lay. Kyubi doesn't clean such a copy, and says so.
- **Its path is in no log line.** The editor and its automation snapshot
  have the file's name alone.
- **Panels with gaps between them have square corners** over a picture.
  GPUI clips what is in a panel to a rectangle, so its round corners are
  covered with the colour of the gap, which here is no one colour.

Reason: chat programs and editors have such backgrounds, and what
usually spoils them is text that can't be read on a photo.

### D1005. The locked-down process may answer with a cleaned font, which Kyubi looks at before the system reads it (accepted; the choices listed as proposed are proposed)

- **D850 says an answer is a size and pixels, and never a file that
  something else would decode.** A theme's font is the one exception:
  GPUI takes fonts as files, and the system reads them. This narrows
  D850 for fonts alone, and never for anything received in a message.
- **The locked-down process cleans the file** (`kyubi-fonts`): the
  OpenType Sanitizer writes every table anew, the font's program goes,
  and so do colours, pictures and variations. A file of more than 32 MiB
  is refused, and an answer of more than 64 MiB is not read.
- **Kyubi then looks at the answer in safe Rust**, since a file can take
  over the process that cleans it: only the tables that are kept, no
  program in any glyph, and only names that Kyubi gave. Anything else
  refuses the font. What is left to trust is how the system reads the
  outlines and the shapes, so a theme's fonts are asked about once.
- **Kyubi names the font.** A theme can't bring one under the name of
  the face that Matrix IDs are drawn in (D123, D888).
- **A theme's font is a folder** (**proposed**): `interface = "inter"`
  takes every file in the theme's `fonts/inter/`, one for each weight
  and slant, before a font of that name on the system.

Kyubi's program `kyubi-decoder` thereby links C++, which D851 keeps out
of it for pictures. No picture's process calls it: each file has a
process of its own, and only one that was asked for a font does.

Reason: fonts are the last asset a theme can't bring. Browsers draw the
fonts of any web page after the same sanitizer.

### D1006. A theme's fonts are used once the user said yes to those very files (accepted; the choices listed as proposed are proposed)

- **Kyubi asks before a theme's font files are used**, as the plan has
  it. Until there is an answer, Kyubi's own font is drawn in their
  place, and no file goes to the cleaner.
- **The answer is for the files, not for the theme's name.** It is kept
  under one SHA-256, over the sorted SHA-256 of each of a font's files.
  So other files in the same folder are asked about again, and the same
  files in another theme, or under other names, are not.
- **It is kept as a setting**, `appearance.fonts.files`, in the
  application's file, so that it can be seen and taken back. A theme
  can't set it (D886).
- **A folder's name comes first.** `inter` in `appearance.fonts` or in a
  theme is the folder `fonts/inter/` of the themes that the fonts are
  taken from, in the order of D881, and only then a font of that name
  that Kyubi or the system has. It is written as the folder is, in plain
  letters, digits, `.`, `-` and `_`, so it can't take the place of
  "Source Sans 3", which a user who chose nothing has.
- **Until a yes, and after a no, Kyubi's own font is drawn**, not one
  the system has under the same name. One file that can't be cleaned
  refuses the whole font. Where the process that cleans doesn't start,
  Kyubi waits and tries three more times, and then says so and leaves it
  at that until the themes are read again.
- **The files are those that end in `.ttf`, `.otf`, `.woff` or
  `.woff2`**, directly in the folder. A licence text beside them is
  passed over, and a collection (`.ttc`) isn't taken.
- **At most 16 files and 64 MiB** make one font (**proposed**): four
  weights, upright and slanted, need eight.
- **A no is not asked again** and is no fault. Kyubi's own font stays.
- **The question is no dialog** (**proposed**). It stands above the
  status bar, takes no keys from anybody, and each answer is a named
  action. A theme that was only being tried on would otherwise stop
  everything for a question about its font.

Reason: the system's font reader is the one part of a theme's way that
Kyubi can't lock away, so the user decides about it, once, knowing which
theme it is.

### D1007. A file that a setting or a theme names is read only from this computer (accepted)

- **On Windows a path can name another computer**, `\\host\share\a.png`,
  and so can a link on the way to a file. Asking whether such a file is
  there makes the system connect to that computer, past Tor and every
  proxy, and may offer it a proof of the user's Windows password
  (inferred from what Windows does for links, not tried).
- **`kyubi_settings::here::leads_away` is asked first**, before anything
  touches the file. It lets through a path from the root of a drive and
  refuses all else: shares however they are written, devices, relative
  paths. It reads the links on the way one by one and follows none.
- **The picture behind the window is refused with a reason** in the
  status bar and in the editor. A theme with such a link anywhere among
  its files, icons, pictures and fonts is not listed, and nothing is
  saved into it.
- **Watching a folder follows no link either.** On Windows the watch
  gets what kind of file is new with the news of it, instead of looking
  at the file. Only NTFS gives that. Other file systems are watched as
  before, and a link that appears there is followed: on a company's
  share, where Windows by default follows none to another computer (from
  its documentation, not tried), and on drives that mostly know no
  links.
- **What can be read in two ways is refused**: a name that ends with a
  dot or a space, which Windows takes away from some paths and not from
  others, and a link that names a root but no drive.
- **What the user has connected stays theirs**: a drive letter for a
  folder on another computer, a `themes` folder that is a link, and
  settings that lie on a company's server, with the themes in them.
- **Any setting that names a file asks it too**, before its first use.
  Today `appearance.window.picture` is the only one that is read;
  `privacy.attachments.ffmpeg_path` has it as a condition in TODO.md.

Reason: settings are shared as text to paste and themes as folders, so
either can be a stranger's, and a picture must not tell a stranger where
a user of Tor is each time Kyubi starts.

### D1008. What shows through, and when, is the theme's and the user's choice (accepted; the choices listed as proposed are proposed)

Supersedes what D884, D1000, D1001, D1002 and D1004 fix without need.
What those say about how text is kept readable stays.

- **A limit of taste is a default.** The theme's author can change it
  and the user can change it after them, in the order that every value
  has (D881). Only what guards security, or what cannot be drawn, is
  fixed, and each such limit says why.
- **Each part has its own opacity.** `appearance.window.opacity` is that
  of the window bar and the status bar, and of every part that says
  `auto`. Beside it `navigator_opacity`, `messages_opacity` and
  `cards_opacity` are for the navigator in a dock, for every other
  panel, and for what lies on a panel in a colour of its own: fields,
  cards, code and marked rows. Each takes 0 to 100 percent or `auto`.
- **`auto` is what was fixed until now.** Panels are solid over the
  desktop, and as see-through as the bars over a picture. The navigator
  is as see-through as the bars. Cards are solid. In a window through
  which nothing shows every part is solid, cards too, whatever is set
  for them.
- **High contrast is solid until somebody says otherwise.** With
  `appearance.window.in_high_contrast` the effect, the picture, the
  grain and the system's accent colour are there too, and what is kept
  readable is then kept at 7:1.
- **The user's own effect wins over the system's setting for
  transparency**, and a theme's gives way to it: the system's setting is
  the user's own too, and a theme's author doesn't know it. Windows
  itself draws one colour in place of Mica while its setting is off
  ([Microsoft](https://learn.microsoft.com/windows/apps/design/style/mica),
  read 2026-12-26), which Kyubi can't change.
- **`clear` is a fifth effect**: what is behind the window, neither
  blurred nor tinted by the system. It is drawn wherever a window can be
  see-through at all, also where the system's setting is off and the
  user chose it. No other effect turns into it by itself (**proposed**),
  since a theme that asks for a blur wasn't made for sharp edges behind
  text.
- **A grain lies on a picture too**, and on whatever else shows through
  a panel. With `keep_readable` it is no stronger than leaves the text
  readable on all of that together (component 171). The opacity takes
  the room first: over the desktop a grain is often left out while text
  is kept readable, unless the part is more opaque than its text needs.
- **A theme can turn `keep_readable` off for its own look**, and the
  user can turn it on again. It is on where neither says anything.
  Security marks keep their contrast either way (D885).
- **The bounds that were a matter of taste are gone**: opacity runs from
  0 percent, and grain up to 100. Those of a shape are wide enough for
  any look that can still be used: corners to 32 pixels, spacing from 50
  to 200 percent, gaps to 40, lines to 6, shadows to 64.
- **Panels and messages can be cards that float** (**proposed**), so
  that a theme can look like the `cards` style of the mockup:
  `panel_corners` for panels with gaps, for tabs and for cards, apart
  from the corners of buttons, `panel_shadows` under them, and
  `message_cards` with `message_gaps`. On cards each message has its
  own, also where several come from one person.
- **A shape changes no opacity.** D1000 made the navigator solid where
  there are gaps between panels, so that one colour could cover its
  round corners, and D1004 made them square over a picture. A user who
  set gaps saw a navigator that had stopped being see-through, and
  reported a fault. Now the corners are round and the opacity is as it
  was asked for, with gaps and without. GPUI clips what is in a panel to
  a rectangle, so each ground at a corner, and each coloured bar there,
  is drawn round itself. The gap is as see-through as the bars, and bare
  over a picture.
- **People's pictures are round until somebody says otherwise**
  (`round_people`). Without it they have the corners of rooms, and then
  only the place and the name tell a person from a room.
- **A field is sunk in where buttons are raised** (**proposed**), so
  `raised` has both edges that its theme asks for.
- **What stays fixed, and why.** A line is at least one pixel thick,
  because the outline tells which field has the keys. A theme gives only
  the settings that are listed (D886), and no security mark (D885).
  Menus, dialogs and a dock that lies over the centre are solid, because
  GPUI cannot blur what Kyubi itself draws, so text would lie on text.
  The system draws nothing behind a window that has a picture, which
  hides all of it. Text is smoothed in shades of grey in a see-through
  window, because GPUI turns ClearType off there.

Reason: which look somebody can read and likes is theirs to say. A
default that is safe serves whoever doesn't care, and a limit only takes
something from whoever does.

### D1009. Matrix IDs follow the code font (accepted)

Supersedes the third point of D888, and what D123 asks of a face that is
not Kyubi's own.

- **User IDs, room addresses, server names, keys and times are drawn in
  `appearance.fonts.code`**, as code is: the user's choice, then the
  theme's, also a font that the theme brings (D1006), then Kyubi's own.
- **Kyubi's own code font stays the default**, and stays checked as D123
  has it: it tells `l`, `I` and `1`, and `0` and `O`, apart. No other
  font has to pass that check.
- **What else guards against look-alike IDs stays**: their colours and
  the server part that is never cut (D123).

Reason: the user decided it on 2026-12-26. A theme might want another
code font, and most code fonts tell those letters apart. A theme's own
font files are asked about before their first use (D1006).

### D1050. The poll dialog is the poll being written (accepted; the choices listed as proposed are proposed)

2026-12-26. The owner asked for a button in the composer that opens and
closes the dialog of a new poll, and for the dialog to be polished: it
took one answer at a time in a field of its own, showed those it had as
plain text, and could only take out the last.

- **A button in a room's composer**, beside the one that attaches a
  file, opens the dialog and closes it, and is drawn as on while the
  dialog is open. It is the action `composer::TogglePoll`, on
  `secondary-l` (**proposed**) in the composer and in the dialog. It
  stands only where the polls module is offered. A thread's composer has
  none, since a poll is started in the room.
- **Every answer is a field**, so each can be changed where it stands.
  There are two at first, and while the last one holds text there is an
  empty one under it, up to the 20 answers a poll can have (MSC3381). An
  empty field is no answer, wherever it stands, and is left out.
- **It looks like the poll it makes.** Before each answer stands the
  mark of a choice: round where a person chooses one answer, square
  where they may choose several.
- **An answer is taken out** by the button at its end, `alt-x`, or
  `backspace` while it is empty, and **moved** by dragging the handle at
  its start, or with `alt-up` and `alt-down`, as a line in VS Code.
- **`enter` goes on**: from the question to the first answer, and from
  one answer to the next. `up` and `down` go through the fields too.
- **One answer or several** is a tick (`alt-m`). Ticked, a person may
  choose as many as there are, whatever is added later, until a lower
  number is set (`alt--`, `alt-=`, or the buttons beside it). It is at
  least 2, and a number above the answers there are counts as all of
  them.
- **What is missing is said** beside the button that sends, which is
  faint until then. Pressing it all the same goes to the field that is
  missing. This departs from D261, by which an answer that cannot be
  given is not drawn: a form whose button is not there yet does not say
  how it ends.
- **Closing keeps what was written** (**proposed**) while the panel is
  open, as the composer keeps a draft; *Discard* (`alt-shift-x`) empties
  it. Before, `escape` threw a half-written poll away.
- **Keys are in the tooltips**, except on the two buttons at the end:
  key caps took as much room as the labels.
- **Writing in it keeps a preview**, as writing in the composer does
  (D99).

The core decides what the form does (`kyubi_core::poll::form`,
[verification.md §181](verification.md#181-the-poll-form)): which fields
there are, which one the keys go to next, which are answers, and how
many a person may choose. Whether the poll can be sent stays
`check_poll_draft` (PL-17).

Reason: the owner's request. A form in which each answer is a field is
what WhatsApp, Telegram and Discord have, and what D200's newcomer
expects; the keys are those of a list that is typed.
