# Kyubi

A desktop Matrix client written in Rust with
[GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) and
a decision-making core formally verified with
[Verus](https://github.com/verus-lang/verus).

It is designed for the mouse and the keyboard alike. If you have used
Discord or Element you can click your way around it from the first
minute, and if you live in vim, tmux or VS Code you never have to touch
the mouse: every action has a key or a place in the command palette, and
splits, tabs and scripting are there once you want them. That is the
aim, and
[some of the mouse's side](docs/ui-and-keyboard.md#for-newcomers-and-power-users-alike)
is still missing.

Kyubi runs several Matrix accounts online at once in a single window of
freely tiled panels and docks, routes any account through a built-in
[Arti](https://gitlab.torproject.org/tpo/core/arti) Tor helper, and adds
Matrix features and MSCs as self-contained crates behind runtime gates.
It is also an open experiment in how far AI-written Verus proofs reach
in a practical desktop application, with every attempt and an
independent audit recorded in the repository.

![Kyubi in its dark theme: accounts along the top of the navigator, spaces down its left side, a tree of rooms and subspaces, and a room's timeline with its members in a sidebar](docs/screenshots/workspace.png)

*A development build against a local throwaway homeserver (2026-12-17),
in the dark theme of [Suzuri](docs/design-language.md), Kyubi's design
language. The accounts, rooms and messages are made up.*

## Current state

As of 2026-12-23, Kyubi is under active development in milestone
**M6 (first usable release)**
([docs/milestones.md](docs/milestones.md)). Milestones M0 through M5 are
complete: the workspace, GPUI shell, verified layout tree, multi-account
Matrix actors, scoped settings, Tor helper, network-leak harness, and
end-to-end encryption stack are all built and tested in CI on Linux and
Windows. Of M6, the features planned for the first release are built:
threads, spaces, pins, polls, reporting, and panels that split, dock and
come back after a restart.

There is no installable package yet. What is still open before a first
release is listed under
[M6](docs/milestones.md#m6-first-usable-release).

## Screenshots

### Several accounts side by side

Every panel belongs to one account, whose colour runs down its edge and
whose user ID its composer sends as.

![Two rooms open side by side through two different accounts, each composer naming the user it sends as and the room it sends to](docs/screenshots/two-accounts.png)

### Light theme

![The same workspace in the light theme](docs/screenshots/workspace-light.png)

### Command palette

The command palette lists what you can do from where you are, in plain
words with each command's keys. Every behaviour is also a named GPUI
action, reachable from the keymap, the `which-key` pending-key overlay,
hint mode, and `kyubi-ctl do`.

![Command palette open over a room, listing commands in plain words with their groups and key bindings](docs/screenshots/command-palette.png)

### Scoped settings editor

Settings resolve across layered scopes (defaults, application, profile,
account, space, room, policy, and `--set` overrides) and show where each
effective value came from and which keys a narrower scope may not
change.

![Settings editor showing application, profile, and account scopes, max-scope rules, and effective value origins beside a live timeline](docs/screenshots/settings-editor.png)

## Implemented features

### Workspace, keyboard, and accessibility

- **Tiled workspace (`kyubi-ui`, `kyubi-core::layout`).** Free tiling
  centre plus left, right, and bottom docks: split, split-out, merge,
  swap, rotate, flip axis, collapse, zoom, resize, equalize, tabs, and
  directional focus movement. All layout state lives in `kyubi-core`;
  `kyubi-ui` reconciles GPUI entities from it.
- **Full keyboard control.** A default keymap of single chords, a
  `standard` preset with the keys of a browser and a `vim` preset with a
  modal composer beside it (`controls.keyboard.preset`), fuzzy-ranked
  command palette (`:`), `which-key` overlay for pending key sequences,
  and hint mode (`secondary-j`, which is `ctrl-j`, or `cmd-j` on macOS).
- **Themes.** Built-in light and dark themes that follow the operating
  system's appearance or the `appearance.colours.mode` setting, with
  their own bundled typefaces and contrast checked by the verified core.
- **Accessibility.** AccessKit roles, labels, `accessibility_id`s, and a
  live-region announcer for screen readers, checked out of process in CI
  against AT-SPI and tested on Windows with UIA and NVDA.

### Multiple live accounts and encryption

- **Simultaneous accounts (`kyubi-matrix`).** Each account runs its own
  actor on `matrix-sdk` 0.20 with simplified sliding sync (MSC4186),
  restored at startup on a jittered schedule so accounts do not connect
  in lockstep.
- **Navigator and per-panel context.** A single navigator holds the
  accounts, the browsed account's spaces, and a folding tree of rooms
  and subspaces with a filter; every timeline, thread, and settings
  panel is bound to its own account context with colour and label
  markers, and sending-account checks ensure messages, receipts, and
  typing notices leave only from the focused panel's account.
- **End-to-end encryption.** Encrypted SQLite state and crypto stores
  sealed with keys in the OS keyring (`keyring-core`), cross-signing,
  interactive SAS emoji verification panel, key backup and recovery-key
  display, and MSC4268 room-key history sharing on invite.
- **Local key pool (`kyubi-core::key_pool`).** Own accounts in the same
  profile can decrypt messages locally through each other's clients
  without exporting or forwarding room keys over Matrix. Pooled messages
  show a shared-key badge and require confirmation before replying,
  quoting, reacting, pinning, or reporting.

### Privacy and network isolation

- **One HTTP constructor (`kyubi-net`).** Only `kyubi-net` builds a
  `reqwest::Client`, taking `kyubi-core`'s `EgressPermit` by value;
  clippy's `disallowed-methods` lint and a canary crate reject other
  call sites. Every client uses explicit `.no_proxy()` or one SOCKS
  endpoint, bundled Mozilla roots (`webpki-root-certs`) when OS
  revocation fetches are disallowed, per-hop redirect checks, and
  optional IPv4-only binding.
- **Built-in Tor helper (`tor/kyubi-tor`, `tor/kyubi-socks`).** Separate
  Cargo workspace embedding `arti-client` 0.49 behind a Verus-verified
  local SOCKS5 bridge with per-account circuit isolation and fail-closed
  routing for `tor` and `tor-external` accounts.
- **Wire parity and leak checks.** No kyubi-specific device name,
  User-Agent, or unstable identifier is sent on the wire; header and JA4
  TLS ClientHello golden tests and an in-process network-leak harness
  (`just leak-test`) check this in CI.
- **Content and host privacy.** Attachment sniffing, metadata inventory,
  image stripping, and pre-upload review dialog (`kyubi-media`);
  rich-text HTML sanitization (`kyubi-core::rich_text`); screen-capture
  exclusion enabled by default on Windows; concealed clipboard copies on
  Windows; and redacted structured logs with an outline reader
  (`kyubi logs`).

### Scoped configuration

- **Three formats (`kyubi-settings`).** JSONC, TOML, and YAML files with
  lossless UI editing, JSON Schema validation, file watching, and
  security-ordered tightening rules enforced by `kyubi-core::settings`.
- **One configuration for every system.** A block such as
  `"[os=windows]"` holds settings for one system, and `os=macos` in
  `when` does the same for an entry of your keyboard shortcuts file.
- **CLI inspection.** `kyubi config check`, `path`, `defaults`,
  `schema`, `convert` and `get <key> [--explain] [--profile <name>]`
  read and validate settings without starting the GUI or network.

### Modular features and MSCs

Six feature modules are built and linked by default behind
`kyubi-feature-api`'s runtime gates (build, user flag, server
capability, room power levels, and egress policy), alongside a generic
fallback renderer and source viewer for unclaimed events:

| Crate | Scope | Status |
|---|---|---|
| `kyubi-feature-spaces` | Spaces and space hierarchy (MSC1772, MSC2946), space browser, space child edits | Built and tested |
| `kyubi-feature-threads` | Threads, threaded receipts, thread notifications, and subscriptions (MSC3440, MSC3771, MSC3773, MSC4306, MSC4308), thread panel and thread list | Built and tested |
| `kyubi-feature-polls` | Polls (MSC3381), inline renderer, voting, creation dialog, encrypted poll support | Built and tested |
| `kyubi-feature-pins` | Pinned events (`m.room.pinned_events`) and pinned-events list | Built and tested |
| `kyubi-feature-reporting` | Reporting rooms, users, and events (MSC4151, MSC4260, MSC4277) | Built and tested |
| `kyubi-feature-broadcast` | Sending one message to several rooms (`/broadcast`), chosen in a picker or by what is open | Built and tested |
| `kyubi-feature-bots` | The commands that a room's bots offer (MSC4391), in the composer's `/` menu | Built; off by default |

Core timeline support also includes replies, edits, reactions, rich text
with `matrix:` and `matrix.to` links, avatars, a filterable member list
in a sidebar or a panel of its own with Room v12 creator ordering
(MSC4289), desktop notifications with do-not-disturb, and composer slash
commands.

### Formal verification

Kyubi's own decisions are verified with Verus.
**Its cryptography is not.** That comes from the Matrix SDK, vodozemac,
RustCrypto, rustls and AWS-LC, which are widely used and partly audited.
The curve arithmetic behind key agreement and signing is proved correct
with Lean by its authors, in source form. For messages, nothing is
proved about timing or about the compiled program
([what is proved, and what more would take](docs/research/2027-01-02-verified-and-post-quantum-crypto.md)).

All pure decision logic lives in `kyubi-core` and `tor/kyubi-socks`,
which depend on `vstd` alone and do no I/O:

- **39 verified components** across `kyubi-core` (38 modules: workspace
  layout, settings resolver, key-pool policy, egress and network policy,
  Matrix identifier and URI parsers, device names, log redactor, feature
  gates, sending-account checks, notifications, timing schedules,
  keyboard tools, rich-text sanitizer, attachments, account state,
  storage, polls, threads, spaces, members, theme contrast, and more)
  and `kyubi-socks` (SOCKS5 handshake parser and credential map).
- **Zero trusted assumptions.** Both `trusted.rs` modules are empty.
  Verification runs unfocused with `--no-cheating` (then a scan of the
  public API, D75), and plain `cargo build` checks ghost erasure.
- **Recorded experiment.** 89 entries in
  [docs/verification-ledger.md](docs/verification-ledger.md) track proof
  sizes, solver times, and Verus limitations. A 2026-12-06 audit
  ([docs/audits/2026-12-06-verus.md](docs/audits/2026-12-06-verus.md))
  measures what the proofs actually catch with seeded bugs and where
  they fall short. Four shell crates (`kyubi-matrix`, `kyubi-settings`,
  `kyubi-media`, `kyubi-tor`) are wired for verified islands.

### Testing and live app automation

- **`kyubi-ctl` and `kyubi-automation` (dev-only).** A local-socket
  automation endpoint, compiled out of release builds and checked absent
  by `just release-check`, lets agents and developers launch isolated
  fixture sessions, inspect semantic snapshots, dispatch actions and
  keystrokes, drive scripted Matrix peers, inspect the OS accessibility
  tree, replay recordings, and capture screenshots.
- **CI tiers.** GitHub Actions runs formatting, clippy (with the lint
  canary), rustdoc, `cargo-deny`, unit/property/insta snapshot tests,
  GPUI view tests, Verus verification, mock/real/GUI/leak end-to-end
  tests against a throwaway `tuwunel` homeserver, fuzz smoke runs, and
  release-artifact checks. A private `chutney` Tor tier runs locally
  with `just e2e --tier tor`.

## Still open

Work remaining for M6, M7 and beyond is tracked in [TODO.md](TODO.md)
and [docs/open-questions.md](docs/open-questions.md). Notable gaps
today:

- Platform icons and mascot art, and showing images in the timeline.
- User keymap file loading, named/saved layouts, and palette entries for
  actions that take arguments.
- Remaining accessibility click handlers, splitters, masked password
  login inputs, and a VoiceOver pass. Orca reads the timeline as `j` and
  `k` move, but its flat review reaches nothing in the window
  ([Q131](docs/open-questions.md#settled-by-a-test-or-prototype); the
  flat-review gap is in [TODO.md](TODO.md#accessibility)).
- User-configured HTTP/SOCKS proxy route wiring (currently refused
  rather than falling back), and concealed clipboard marking on macOS
  and Linux.
- Post-first-release modules in
  [docs/features-and-mscs.md](docs/features-and-mscs.md#roadmap):
  MatrixRTC calls, image packs, live location, extended profiles, and
  moderation/policy servers.

## Building and checks

The workspace pins **Rust 1.100.0** (edition 2024) in
`rust-toolchain.toml` to match Verus `0.2026.11.22.1ce6a59`
([docs/dependencies.md](docs/dependencies.md)). Development tasks run
through [`just`](https://github.com/casey/just) and
[`uv`](https://docs.astral.sh/uv/):

```sh
just lint         # No build: Markdown, REUSE, rustfmt/verusfmt on changed files, Verus API scan
just check        # lint, then the clippy, Verus and erasure stages the branch's changes affect
just verify       # cargo verus verify --no-cheating, then scripts/verus-api-check.py
just ci           # Full local suite: lint canary, clippy, rustdoc, cargo-deny, nextest, insta, Verus
just e2e          # End-to-end tiers (mock, real tuwunel, GUI via kyubi-ctl, leak, private Tor)
just leak-test    # In-process network-leak harness
just dev-run      # Build automation binaries, seed throwaway tuwunel, launch isolated dev instance
just land         # Check the branch on CI and land it on master
just app-install  # No build: install the app CI built from master, on Windows or Linux
```

Day to day nothing has to be compiled locally: GitHub Actions checks
each pushed branch, runs any command on request and builds the app. This
works in a fork too, once you enable Actions on its Actions tab.
Building the full GUI, `matrix-sdk`, and `arti` locally requires Visual
Studio C++ Build Tools and NASM on Windows and takes ~10 GB of disk
space. See [AGENTS.md](AGENTS.md#committing) and
[docs/testing-and-automation.md](docs/testing-and-automation.md) for the
local/CI workflow and `just ctl-fetch`.

## Repository layout

| Path | What it is |
|---|---|
| `crates/` | Root Cargo workspace: `kyubi`, `kyubi-ui`, `kyubi-core`, `kyubi-matrix`, `kyubi-net`, `kyubi-media`, `kyubi-decoder`, `kyubi-fonts`, `kyubi-settings`, `kyubi-feature-api`, six `kyubi-feature-*` modules, `kyubi-platform`, vendored `gpui_tokio`, and dev-only automation/e2e crates |
| `tor/` | Separate Cargo workspace for `kyubi-tor` (`arti-client`) and `kyubi-socks` (Verus-verified SOCKS5 parser) |
| `fuzz/` | Nightly `cargo-fuzz` targets |
| `lint-canary/` | Standalone crate checking that disallowed-method lints reject unauthorized network/sleep calls |
| [docs/](docs/README.md) | Design record, architecture, decision records, verification specs, ledger, and dated research/audits |
| [docs/open-questions.md](docs/open-questions.md) | Open questions numbered `Q1`, `Q2`, ... |
| [TODO.md](TODO.md) | Open work and completed milestone evidence |
| [AGENTS.md](AGENTS.md) | Rules and workflows for coding agents and contributors |
| [.agents/skills/](.agents/skills/) | Project-neutral skills (`rust`, `verus`, `gpui`, `matrix-sdk`, `app-automation`) |
| [LICENSE](LICENSE) | GNU General Public License, version 3 or later |

The name is *kyūbi*, Japanese for "nine tails": one fox, many tails,
many accounts. There is an unrelated commercial Windows desktop app
called Kyubi (kyubi.dev); the name was kept knowing that.

Copyright The Kyubi contributors. Kyubi is free software under the GNU
General Public License, version 3 or later ([LICENSE](LICENSE)).
