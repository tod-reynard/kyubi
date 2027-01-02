# Rust in kyubi

This is the kyubi-specific companion to the generic `rust` skill in
[.agents/skills/rust/](../../.agents/skills/rust/SKILL.md). An agent
loads the skill for Rust itself (house style, lints, idioms, errors,
async, tests, dependencies, security, logging, Windows) and reads this
file for kyubi's choices: the pinned stack, which crate code goes in,
kyubi's lint and `clippy.toml` entries, the commands for two workspaces,
worked examples, and the gotchas that are correct Rust and wrong for
kyubi. Where the skill's defaults and this file differ, this file and
the design documents it links win, as the skill's first move says.

Three failures are specific to kyubi and none of them is a compiler
error: a decision written outside the verified core
([D15](../architecture.md#decision-records)), an HTTP or Matrix client
built outside its one constructor
([architecture, boundary 3](../architecture.md#shape-of-the-system)),
and an identifier in text that leaves its call site
([AGENTS.md](../../AGENTS.md#rules-that-bind-from-the-first-line-of-code)).
Most of this file exists to prevent those three.

The design is in the documents linked from each section, and the binding
rules are in
[AGENTS.md](../../AGENTS.md#rules-that-bind-from-the-first-line-of-code).
This file restates neither at length. Verus-specific conventions (pins,
`verus_only`, the trusted module, proof commands) are in the sibling
[verus.md](verus.md); GPUI and matrix-sdk conventions are in
[gpui.md](gpui.md) and
[matrix-sdk.md](matrix-sdk.md).

Status: the workspace exists since milestone M0 (2026-11-29): both
`Cargo.toml` trees, the lockfiles, `rust-toolchain.toml`,
`rustfmt.toml`, both `clippy.toml` files, `deny.toml` and the `just`
recipes. Since M1 and M2 (2026-11-30) the crates hold code: the actors,
the network constructor, logging and the tests
([milestones.md](../milestones.md), checked 2026-12-18). Those files and
the code win over this file; where they disagree, fix whichever is wrong
in the same commit ([AGENTS.md, Skills](../../AGENTS.md#skills)). Status
words follow [AGENTS.md](../../AGENTS.md#changing-the-design):
**decided** is backed by an accepted D-record, **proposed** is a
recommendation, **open** has a Q-number, and *verified* means proved by
Verus and nothing else. Of the records this file cites, D2, D11, D12,
D13 and D22 are still proposed; D3, D7 and D19 are superseded by D21,
D23 and D25, and D12's local copy by D46. Versions were checked on
2026-11-28 unless a date says otherwise, and
[dependencies.md](../dependencies.md) wins on any version.

## Contents

- [Before writing Rust here](#before-writing-rust-here)
- [Kyubi gotchas](#kyubi-gotchas)
- [Stack at a glance](#stack-at-a-glance)
- [Toolchain](#toolchain)
- [Two workspaces](#two-workspaces)
- [Crates and what to load](#crates-and-what-to-load)
- [Runtimes and account actors](#runtimes-and-account-actors)
- [The Tor helper process](#the-tor-helper-process)
- [The network boundary](#the-network-boundary)
- [Errors and panics](#errors-and-panics)
- [Types, traits and feature modules](#types-traits-and-feature-modules)
- [Lints](#lints)
- [Unsafe and platform calls](#unsafe-and-platform-calls)
- [Formatting, naming and comments](#formatting-naming-and-comments)
- [Manifests and profiles](#manifests-and-profiles)
- [Dependencies](#dependencies)
- [Logging](#logging)
- [Testing](#testing)
- [Security review](#security-review)
- [Windows](#windows)
- [Tooling, commands and CI](#tooling-commands-and-ci)
- [Done means, and review](#done-means-and-review)
- [Sources](#sources)

## Before writing Rust here

Read, in this order, whatever exists:

1. [AGENTS.md](../../AGENTS.md) and
   [architecture.md](../architecture.md): requirements, the crate map,
   the glossary, the decision records.
2. The root `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`,
   `rustfmt.toml`, `clippy.toml` and `deny.toml`, and `tor/Cargo.toml`,
   `tor/Cargo.lock` and `tor/clippy.toml`, the second workspace
   ([Two workspaces](#two-workspaces)).
3. [dependencies.md](../dependencies.md), which records every planned
   crate with its version, date, licence, MSRV and features.
4. The design document for the area you touch (the requirements table in
   architecture.md names it), and the matching entries in
   [open-questions.md](../open-questions.md) and
   [TODO.md](../../TODO.md).

Use the glossary's words in names and prose ([Naming](#naming)).

## Kyubi gotchas

These defeat a reasonable assumption about kyubi specifically. The
skill's gotchas cover Rust in general.

1. **Placement comes before the function.** Before writing a function in
   a shell crate, apply
   [the placement test](../verification.md#the-placement-test). Focus
   targets, layout edits, resolved settings, gates, which accounts the
   key pool may ask, the account a receipt may go from, sort orders,
   startup delays and notification decisions are all `kyubi-core` work
   ([D15](../architecture.md#decision-records)); the exception classes
   are only those in
   [verification.md](../verification.md#exception-classes).
2. **`cargo +stable` runs the wrong compiler.** rustup's default on the
   development machine is still `stable` at 1.90.0, which cannot build
   matrix-sdk 0.20 (MSRV 1.96). Inside the repository
   `rust-toolchain.toml` selects 1.100.0; outside it, in a scratch
   directory, write `cargo +1.100.0` ([Toolchain](#toolchain)).
3. **`channel = "1.100"` resolves to 1.100.1** (released 2026-11-27).
   Write `channel = "1.100.0"`, the toolchain the pinned Verus release
   names ([D1](../architecture.md#decision-records)).
4. **`tor/` is invisible from the root.** Every cargo command, lint run,
   `cargo deny check` and `cargo verus fmt` needs a second invocation
   pointed at `tor/Cargo.toml`: `-m tor/Cargo.toml` for cargo's own
   commands, `--manifest-path tor/Cargo.toml` for `cargo deny` and
   `cargo verus` ([D5](../architecture.md#decision-records)).
5. **There are two client constructors, not one.**
   `kyubi_net::make_http_client` builds every `reqwest::Client`;
   `kyubi_matrix::account::build_client` builds every
   `matrix_sdk::Client` and always calls `.http_client(..)`.
   `matrix_sdk::Client::builder()` without it builds an unproxied client
   inside the SDK ([The network boundary](#the-network-boundary)).
6. **The User-Agent is `matrix-rust-sdk`, never kyubi's.**
   `http_client(..)` makes matrix-sdk ignore its own `user_agent`, so
   `kyubi-net` sets `SDK_DEFAULT_USER_AGENT` itself
   ([D23](../architecture.md#decision-records)). Nothing that leaves the
   machine says `kyubi`; local file, keyring and log names may.
7. **The key-pool token is `KeyPoolPermit`.** Older text said
   `KeySharePermit` and, before that, `ShareGrant`, for D12's copy,
   which D46 superseded
   ([verification.md](../verification.md#how-the-shell-uses-the-core)).
8. **Core formatting lives in `kyubi-core::fmt`.** The orphan rule stops
   a shell crate implementing `Display` for a core type, so `kyubi-core`
   holds `Debug` and `Display` impls in one module outside `verus!`,
   impls only and no logic ([D30](../architecture.md#decision-records),
   Q26).
9. **Never `panic = "abort"`.** Account actors are supervised through
   `JoinError`; an abort turns one account's panic into the whole
   window's exit ([Manifests and profiles](#manifests-and-profiles)).
10. **Logs are written by name.** Every kyubi event passes a constant
    from its crate's `log_events` module as `name:`; a string literal or
    `format!` there fails the source-walk test ([Logging](#logging)).
11. **`inventory` registration compiles under `forbid(unsafe_code)`.**
    rustc does not report the unsafe code inside `inventory::submit!`'s
    expansion
    ([Q53](../open-questions.md#settled-by-a-test-or-prototype), tested
    on Windows 2026-11-29), so registering crates carry `forbid` too
    ([Unsafe and platform calls](#unsafe-and-platform-calls)).

## Stack at a glance

Versions as read on 2026-11-28 for
[dependencies.md](../dependencies.md), which is authoritative.

| Job | Kyubi's choice | Status |
|---|---|---|
| Toolchain | Rust 1.100.0 in the root `rust-toolchain.toml`, with rustfmt and clippy | decided, [D1](../architecture.md#decision-records) |
| Edition and MSRV | Edition 2024; `rust-version = "1.100"` in each workspace's `[workspace.package]`. The verified crates verify and build on 2024 too ([Q55](../open-questions.md#settled-by-a-test-or-prototype), 2026-11-29) | in the manifests since M0 ([dependencies.md, Rust](../dependencies.md#rust)) |
| GPUI | `gpui = { package = "gpui-pre", version = "=0.3.14" }`, with `gpui-component` and `gpui-base` `=0.11.0` in `kyubi-ui` only. Never the crates.io `gpui` 0.2.2 | proposed, [D2](../architecture.md#decision-records) |
| Async | tokio 1.54.1, one multi-thread runtime owned by the `kyubi` binary, bridged to GPUI through `gpui_tokio`, and one for each running account | the bridge decided ([runtimes and threads](../architecture.md#runtimes-and-threads)), a runtime for each account proposed ([D233](../architecture.md#decision-records)); vendoring `gpui_tokio` proposed ([dependencies.md](../dependencies.md#gpui_tokio-vendored)) |
| Matrix | matrix-sdk and matrix-sdk-ui 0.21.0 from crates.io, one `Client` per account | decided, [D4](../architecture.md#decision-records) |
| HTTP | reqwest 0.13.5 in `kyubi-net` only, `default-features = false` plus `rustls`, `socks`, `http2`, `gzip`, `stream` | decided boundary, [D16](../architecture.md#decision-records), [D20](../architecture.md#decision-records) ([features](../dependencies.md#kyubi-net-http)) |
| TLS | rustls with aws-lc-rs, as matrix-sdk's defaults leave it but for the key exchange (`network.connections.key_exchange`, in `kyubi-net`'s `tls.rs`) | decided for the root workspace by [D23](../architecture.md#decision-records) and [D720](../architecture.md#decision-records), proposed for `tor/` ([TLS](../dependencies.md#tls-one-crypto-provider)) |
| Errors | thiserror 2 in library crates; anyhow 1.0.105 in the two binaries' startup code, tests, and at GPUI's `anyhow` boundary; miette only in the `kyubi config check` CLI | proposed ([Errors and panics](#errors-and-panics)) |
| Logging | tracing 0.1.44; kyubi's own JSON Lines layer that redacts through `kyubi-core` before serializing; never tracing-subscriber's `json` feature | proposed, [D22](../architecture.md#decision-records) |
| Tests | cargo-nextest 0.9.152 plus `cargo test --doc`; proptest 1.12.0; insta 1.49.0; `FakeAccount` behind `AccountHandle`; matrix-sdk's `MatrixMockServer` | the `AccountHandle` boundary is decided; the rest proposed ([Testing](#testing)) |
| Config files | `toml_edit` and `jsonc-parser` as the lossless editors; YAML read through `serde-saphyr` and edited with `yaml-edit` locating entries | lossless editing decided by [D9](../architecture.md#decision-records); YAML keeps meaning and comments but not always style ([D40](../architecture.md#decision-records), after [Q8](../open-questions.md#settled-by-a-test-or-prototype)); the crates planned in [configuration.md](../configuration.md#crates-used) |
| Supply chain | cargo-deny 0.22.2 against both workspaces; cargo-vet 0.10.3 for `gpui-pre` snapshots before a public release | proposed ([supply-chain policy](../dependencies.md#supply-chain-policy)) |

## Toolchain

- **The pin.** One `rust-toolchain.toml` at the repository root, which
  `tor/` inherits ([dependencies.md, Rust](../dependencies.md#rust),
  [verification.md, Pins](../verification.md#pins)):

  ```toml
  [toolchain]
  channel = "1.100.0"
  components = ["rustfmt", "clippy"]
  ```

- **Why not 1.100.1.** The Verus launcher runs
  `rustup run 1.100.0 -- rust_verify`, so a newer toolchain would
  compile the graph with two compilers, which D1 exists to prevent.
  1.100.1's only fix is a regression in which some types were not
  inferred as implementing `Iterator`; kyubi does not get it, so if a
  valid `Iterator` impl is rejected or not inferred, suspect the
  toolchain before the code.

- **What is installed.** [Q3](../open-questions.md#for-the-user) was
  answered on 2026-11-29 and the tools in
  [AGENTS.md, The toolchain](../../AGENTS.md#the-toolchain) are on the
  development machine. Do not install other versions over them. Still
  not installed, and each needing the user's go-ahead: a nightly
  toolchain, cargo-insta, cargo-fuzz and kani-verifier. NASM 3.02 was
  installed through Scoop on 2026-11-29
  ([Q29](../open-questions.md#for-the-user)), so aws-lc-sys assembles
  from source
  ([dependencies.md, Installed](../dependencies.md#installed-on-the-development-machine)).

- **`rust-toolchain.toml` exists** (M0, 2026-11-29), so rustup selects
  1.100.0 inside the repository by itself.

- **Bumping.** Only with a Verus release that moves its toolchain, in
  one commit with `vstd` and the Verus binary
  ([D1](../architecture.md#decision-records),
  [verus.md, Pins](verus.md#pins)).

## Two workspaces

The root workspace holds `crates/`; `tor/` holds `kyubi-tor` and
`kyubi-socks` (**decided**, [D5](../architecture.md#decision-records)),
because arti-client and matrix-sdk each bring a SQLite of their own
([dependencies.md](../dependencies.md#two-workspaces-and-the-libsqlite3-sys-conflict)).
So, while D5 stands:

- Never add matrix-sdk or matrix-sdk-sqlite to `tor/`, and never add
  arti-client or a `tor-*` crate to the root workspace. Both link
  `sqlite3`, of which a graph can hold one alone, and the root's is
  patched to encrypt ([D761](../architecture.md#decision-records)).
- Each workspace has its own `Cargo.lock` (both committed), its own
  `[workspace.lints]` block (`tor/Cargo.toml` repeats the root's) and
  its own complete `clippy.toml`. Workspace lints do not cross
  workspaces, and clippy uses the first `clippy.toml` it finds walking
  up without merging.
- Every command runs twice: `cargo <cmd> ...` and
  `cargo <cmd> ... -m tor/Cargo.toml` (`--manifest-path tor/Cargo.toml`
  for `cargo deny` and `cargo verus`, as in the recipes below). A root
  `cargo fmt`, `cargo tree` or `cargo deny check` does not reach `tor/`.
- One `rustfmt.toml` and one `deny.toml` at the root serve both: rustfmt
  finds the root file walking up from `tor/`, and `deny.toml` is run
  against each workspace's manifest.
  `cargo deny --manifest-path tor/Cargo.toml check` finds the root
  `deny.toml` (shown by its `tor/`-only advisory ignores applying,
  2026-11-29).
- What the two must share (toolchain, the `vstd` pin, tokio, rustls,
  tracing, secrecy and zeroize versions) is in
  [dependencies.md](../dependencies.md#two-workspaces-and-the-libsqlite3-sys-conflict).
- rust-analyzer needs both:
  `rust-analyzer.linkedProjects = ["Cargo.toml", "tor/Cargo.toml"]` in a
  local `rust-analyzer.toml` or editor settings.
- `fuzz/` becomes a third workspace when fuzzing starts
  ([dependencies.md, fuzzing notes](../dependencies.md#errors-tests-and-fuzzing)).

## Crates and what to load

The [crate map](../architecture.md#crate-map) decides what each crate
holds and depends on. Which skill references an agent loads for each:

| Crate | Holds (summary) | Load |
|---|---|---|
| `kyubi-core`, `kyubi-socks` | Every decision over plain data, inside `verus!`; `vstd` only | the verus skill and [verus.md](verus.md); the rust skill's `errors-and-api.md` for the shell side of core values |
| `kyubi-net` | `make_http_client(EgressPermit)`, the Tor helper supervisor, bootstrap status | `async.md`, `security.md`, `logging.md`; the matrix-sdk skill and [matrix-sdk.md](matrix-sdk.md) for transport |
| `kyubi-matrix` | Account actors, `build_client`, the key-pool coordinator, keyring access | `async.md`, `security.md`, `logging.md`, the matrix-sdk skill and [matrix-sdk.md](matrix-sdk.md) |
| `kyubi-ui`, feature-module views | GPUI views, the workspace, keymap, themes | the gpui skill and [gpui.md](gpui.md); `async.md` for anything crossing to tokio |
| `kyubi-settings`, `kyubi-settings-macros` | The `Setting` registry, schemas, lossless editing, file watching; `#[derive(Setting)]` | `errors-and-api.md`, `testing.md`; [configuration.md](../configuration.md) |
| `kyubi-feature-api`, `kyubi-feature-*` | `FeatureModule`, `Gate`, registries; one feature or MSC each | [Types, traits and feature modules](#types-traits-and-feature-modules); [features-and-mscs.md](../features-and-mscs.md) |
| `kyubi`, `kyubi-tor` | The two shipping binaries | `errors-and-api.md` (reporting from `main`), `logging.md`, `windows.md` |

Boundary rules a review checks against the crate map:

- `kyubi-core` gains no dependency, no I/O, no async and no derive
  inside `verus!`, and its tests live in shell crates
  ([verus.md](verus.md#what-kyubi-verifies)).
- Feature modules depend only on `kyubi-feature-api`, `kyubi-matrix` and
  `gpui` (whose macros expand to literal `gpui::` paths), never on each
  other or on `kyubi-ui`'s internals. A module view that needs
  `kyubi-ui`'s components is hosted there and enabled by the module's
  gate.
- Code adapted from Zed or another GPUI client keeps its notices and an
  origin comment ([D21](../architecture.md#decision-records),
  [D24](../architecture.md#decision-records)). Code that mirrors Zed's
  `workspace` or `settings` line for line with no origin comment is a
  finding even when it compiles.

## Runtimes and account actors

The decisions are in
[architecture.md, Runtimes and threads](../architecture.md#runtimes-and-threads)
(**decided**). What an implementer needs:

- **Two executors.** GPUI runs the main thread and its own background
  pool. The `kyubi` binary builds one multi-thread tokio runtime at
  startup and hands its handle to `gpui_tokio::init_from_handle`; it
  hosts the Tor supervisor, file watching and what starts and ends
  accounts. `kyubi-tor` has its own runtime in its own process (D5).
- **An account has a runtime of its own**
  ([D233](../architecture.md#decision-records), proposed), made by
  `kyubi_matrix::account::manager`'s `launch`, on which its client is
  built and its actor runs; a login has one in `account::adding`. A
  `tokio::spawn` in the actor's code lands there and ends with the
  account. Work that has to outlive the account is spawned on the
  manager's handle. `Manager::end` ends them all when kyubi quits, once
  the writes they have begun are done. A task that owns the last
  `Client` is spawned through `Handle::current()`, not `tokio::spawn`:
  on a runtime that is shutting down, the latter drops it while it holds
  tokio's context, and the process aborts. Kyubi has no need for tokio's
  `LocalRuntime`.
- **Views reach accounts only through the `AccountHandle` trait**, which
  sends commands to the actor and hands back streams, so view tests
  substitute `FakeAccount`. The trait is deliberate: it exists for the
  fake, and inlining it is a finding. Never await a tokio-only future on
  GPUI's executor; use `gpui_tokio` (the gpui skill).
- **Ownership.** UI state lives in GPUI entities; account state lives in
  its actor and is reached through messages. No `Arc<Mutex<..>>` shared
  between them.
- **One actor per account** owns its `matrix_sdk::Client`,
  `SyncService`, `RoomListService` and open `Timeline`s (glossary,
  *account actor*). It converts SDK items into kyubi's `TimelineRow` and
  entry types on the tokio side, so the GPUI side never calls
  matrix-sdk. Latest-value status (sync state, Tor bootstrap) goes out
  over `watch`.
- **Two accounts share no runtime and no client.** The key-pool
  coordinator never touches another account's `Client`: it asks that
  account's actor to decrypt, under a `KeyPoolPermit` from the verified
  policy, and no key moves between stores
  ([D46](../architecture.md#decision-records),
  [accounts-and-crypto.md](../accounts-and-crypto.md#which-accounts-are-asked)).
  It opens a span per side ([Logging](#logging)).
- **Actors are sans-IO** ([D18](../architecture.md#decision-records)).
  The loop converts inputs, calls `kyubi-core` or a step function, and
  carries out the answer; a retry delay, a sort order or a "should this
  notify" check written inline is a misplaced decision
  ([verification.md, Sans-IO shells](../verification.md#sans-io-shells),
  [testing-and-automation.md](../testing-and-automation.md#step-functions-and-the-async-shell)).
  The existing step functions are `Handshake::feed`, `restart_step` and
  the actor's `UnknownToken` step.
- **Supervision.** One `CancellationToken` per account, a child of the
  application's. Every actor task belongs to a `JoinSet` or
  `TaskTracker`; an orphaned task outlives its account and leaks state
  between accounts. The code that starts an actor holds its handle and
  logs and surfaces its exit, panic included: an actor that dies
  silently looks to the user like an account with no new messages.
- **Retries.** matrix-sdk's send queue owns retries and local echo.
  Never wrap a send in a retry loop of kyubi's own.
- **Blocking work.** Argon2id passphrase stretching
  ([D14](../architecture.md#decision-records)) and keyring calls go
  through `spawn_blocking` on the account's actor. CPU batches with no
  tokio dependency (image decoding, validating a large file) run on
  GPUI's background executor.
- **Timing between accounts**
  ([D11](../architecture.md#decision-records), proposed;
  [accounts-and-crypto.md](../accounts-and-crypto.md#timing-linkage-d11)).
  Startup spawns each actor after its own delay, which `kyubi-core`'s
  timing schedule computes from a seed the shell draws
  ([verification.md, 11](../verification.md#11-timing-schedule)); the
  shell only sleeps. Which account a receipt or typing notice may go
  from is the core's `ReceiptPermit`, not a check in the view. No
  `join_all` over every account's actor for a user action, and a
  `tokio::time::interval` started for every account at once bursts in
  lockstep. A deliberate multi-account action takes per-account jitter
  from the core's fan-out schedule and has a test.

## The Tor helper process

`kyubi-tor` is a separate binary the GUI spawns and supervises
([D5](../architecture.md#decision-records),
[privacy-and-security.md, The kyubi-tor helper](../privacy-and-security.md#the-kyubi-tor-helper)).

- Spawn it with `tokio::process::Command` and `.kill_on_drop(true)`,
  alongside its stdin-EOF shutdown: dropping the handle kills the child,
  and the closed stdin covers exits where no drop runs. On Windows set
  `creation_flags(CREATE_NO_WINDOW)`, a safe API, so no console flashes
  up.
- Secrets (SOCKS credentials and the rest) go over its stdin, never in
  arguments or environment variables.
- Its stdout is the bootstrap protocol and nothing else; its log lines
  go to stderr, which the GUI reads and wraps as redacted records of its
  own event. It stays a console program.
- Its `main` installs the aws-lc-rs rustls provider before building the
  `TorClient` ([TLS](../dependencies.md#tls-one-crypto-provider)).

## The network boundary

The rules are decided in
[privacy-and-security.md, The one HTTP client constructor](../privacy-and-security.md#the-one-http-client-constructor),
[D6](../architecture.md#decision-records),
[D16](../architecture.md#decision-records),
[D20](../architecture.md#decision-records) and
[D23](../architecture.md#decision-records). In code:

- `kyubi_net::make_http_client` takes an `EgressPermit` from
  `kyubi-core::egress` and builds the client its route names: exactly
  one `Proxy::all` (`socks5h://` to `127.0.0.1` for Tor, never
  `socks5://` or `localhost`, or the user's URL for `proxy`) or
  `.no_proxy()`. Nothing reads a proxy from the environment or the OS.
- `kyubi_matrix::account::build_client` takes that client as a newtype
  only `kyubi-net` can construct and always calls `.http_client(..)`.
  The sanctioned sites of every disallowed path are listed under
  [Sanctioned sites](#sanctioned-sites).
- A route chosen in `kyubi-net` or a feature module instead of taken
  from the core's decision is a defect, and so is a new path off the
  machine without its
  [egress inventory](../privacy-and-security.md#egress-inventory) row
  or, for a third party, the
  [third-party egress review](../privacy-and-security.md#third-party-egress-review).
- Before writing transport code, walk the
  [pitfalls checklist](../privacy-and-security.md#pitfalls-checklist).

## Errors and panics

The skill's `errors-and-api.md` holds the rules; kyubi's placement
(**proposed**):

| Crate | Error type | Why |
|---|---|---|
| `kyubi-core`, `kyubi-socks` | Plain enums of reasons inside `verus!`; `PartialEq` and `Eq` derives allowed ([Q13](../open-questions.md#settled-by-a-test-or-prototype)), `Debug` and `Display` in the `fmt` module (D30) | The verified subset excludes serde ([verus.md](verus.md#public-api-tokens-and-the-rust-subset)) |
| Library crates: `kyubi-net`, `kyubi-matrix`, `kyubi-settings`, `kyubi-ui`, `kyubi-feature-*` | `thiserror` 2 enums, one per unit of fallibility | Callers branch on the variant: retry, show "server not supported", fail closed |
| `kyubi` | `anyhow::Result` in `main` and startup wiring | Nobody matches on a startup failure |
| `kyubi-tor` | `main` returns an `ExitCode`; each failure is a named log event on stderr (M4) | The supervisor sees only the exit; the helper's log names what failed |
| The GPUI boundary in `kyubi-ui` | `anyhow::Error` where a GPUI API returns or expects `anyhow::Result` (task results, `gpui_tokio::Tokio::spawn_result`) | That is GPUI's signature; convert kyubi's typed error at that call, never earlier |

- **`#[from]` hides what D6 and D13 must tell apart.** A blanket
  `#[from] matrix_sdk::Error` relabels every SDK failure as one case;
  write `.map_err(|source| ...)` into the variant the caller acts on.
- **No `#[non_exhaustive]` on kyubi's own error types.** Nothing outside
  the workspace matches them, and the attribute would force `_ =>` arms
  across kyubi's crates.
- **Error text carries no identifiers.** Kyubi's own messages name the
  step, never the data; context goes in structured fields (`acct`, a
  static step name, a status code). A foreign error's `Display`
  (matrix-sdk, ruma, reqwest, url) reaches a log or crash report only
  through the redactor ([Logging](#logging)). The UI builds its message
  from the typed variant and the context the view holds.
- **Errors from `kyubi-core` are authoritative.** Do not retry with
  other arguments to get an `Ok`, and do not take a path that skips the
  check. Permissions arrive as capability tokens
  ([verification.md](../verification.md#how-the-shell-uses-the-core)).
- **Fail closed** ([D6](../architecture.md#decision-records)). For a
  `tor` or `tor-external` account, an unreachable bridge is an error the
  user sees. Nothing retries over another route, and no error path
  builds a different client. A `match` arm that turns any security
  refusal into a default value is a defect.
- **Reporting from `main`.** `kyubi`'s `main` returns `ExitCode`, calls
  `fn run() -> anyhow::Result<()>`, logs the chain through the redactor
  and says itself why it ended: a release build under
  `windows_subsystem = "windows"` has no console ([Windows](#windows)).
  `kyubi-tor`, a console program, may return `anyhow::Result<()>` from
  `main` and report on stderr.
- **Panics.** `kyubi-core` never panics on any input; totality is a
  proved property
  ([verification.md](../verification.md#how-the-shell-uses-the-core)).
  In shell code a panic inside an account actor stops that account
  silently unless its supervisor logs the `JoinError`
  ([Runtimes and account actors](#runtimes-and-account-actors)).
  Unfinished work is an open TODO.md item, and the code that is there
  returns a real error, never `todo!()`.

Worked example, an unchecked sketch in `kyubi-matrix`'s account module:

```rust
#[derive(Debug, thiserror::Error)]
pub enum SyncStartError {
    #[error("the homeserver does not offer simplified sliding sync")]
    SlidingSyncUnsupported,                       // D13: the "server not supported" state
    #[error("the Tor bridge is not reachable")]
    BridgeDown(#[source] kyubi_net::BridgeError), // D6: shown to the user, never retried direct
    #[error("matrix-sdk refused to build the client")]
    Build(#[source] matrix_sdk::ClientBuildError),
}
```

## Types, traits and feature modules

- **Identifiers are newtypes.** `AcctId` (its `Display` is `acct-` and a
  random v4 UUID, so it is unlinkable;
  [accounts-and-crypto.md](../accounts-and-crypto.md#the-account-registry-and-acct-ids)),
  `PanelId`, `NodeId`; ruma's owned IDs (`OwnedRoomId`, `OwnedUserId`,
  `OwnedEventId`) for Matrix identifiers. Never `String` for an MXID, a
  room ID or an `acct-id`
  ([testing-and-automation.md, layer 1](../testing-and-automation.md#1-types-that-make-bugs-uncompilable)).
- **Parse, don't validate.** The core's verified identifier parsers
  (`parse(&str) -> Result<Self, IdError>`) are the model for every
  checked constructor.
- **Exhaustive matches** on kyubi's own enums, matrix-sdk's `VectorDiff`
  and network policies: no `_ =>` arm, so a new variant breaks the build
  where it must be handled.
- **Typestate** for the account lifecycle where an operation is valid in
  one state only, such as an account not yet logged in
  ([accounts-and-crypto.md, States](../accounts-and-crypto.md#states)).
  Actor and connection state machines stay runtime enums.
- **`Debug` by hand** on types that hold tokens or identifiers.
- **The skill's modern idioms are for shell crates.** Inside `verus!`
  the [Rust subset](../verification.md#rust-subset-inside-verus) rules.
  Whether Verus accepts let chains, if-let guards, `!` in type position
  or `use<..>` is untested, so `kyubi-core` and `kyubi-socks` use none
  of them until a verified build shows they work.
- **Generic parameters and iteration** follow the skill's
  `errors-and-api.md` conventions (**proposed** for kyubi): `impl Trait`
  in argument position unless a type is named twice or a caller needs
  turbofish; iterator chains for values, `for` loops for side effects.
- **`FeatureModule` is meant to be implemented, so it is not sealed.**
  Native `async fn` in traits is not dyn-compatible; a
  `dyn FeatureModule` method that must be async returns
  `Pin<Box<dyn Future<Output = T> + Send + '_>>` or uses `async-trait`
  0.1.92, which matrix-sdk already pulls in.
- **`#[diagnostic::on_unimplemented]`** on `FeatureModule` and
  `Setting`, the two traits other crates implement, with a message that
  names the design section.
- **Registration links by name**
  ([D10](../architecture.md#decision-records)). A feature crate linked
  only for its `inventory::submit!` looks unused to
  `cargo::unused_dependencies`; reference it from `kyubi`'s `main.rs`
  with `use kyubi_feature_threads as _;`. That this also keeps the crate
  linked is inferred, not tested.

## Lints

Everything here is **proposed**, to be committed with the first
`Cargo.toml` and checked by the first `cargo clippy`; any entry it
rejects is fixed here in the same commit. The lint names were checked
against the Clippy index for 1.100.0 on 2026-11-28 for the skill's
`lints.md`; the research is [rust-lints.md](../research/rust-lints.md).
The lint set's role in testing is in
[testing-and-automation.md, layer 2](../testing-and-automation.md#2-lints).

### The workspace block

Kyubi takes the skill's
[workspace lint block](../../.agents/skills/rust/references/lints.md#the-workspace-lint-block)
as it stood on 2026-11-29, when the skills were made project-neutral, in
the root `Cargo.toml` and again in `tor/Cargo.toml`. The skill is shared
with other repositories, so a change to its block is not a change to
kyubi's: a commit that updates the skill's `lints.md` checks the block
against this section and records here any lint kyubi adopts or declines,
in the same commit. Once the first `Cargo.toml` exists, its block is the
record and the skill is only its origin.

Kyubi's values in that block:

- `unexpected_cfgs` is enabled, not commented out, because both
  workspaces hold a verified crate:
  `unexpected_cfgs = { level = "warn", check-cfg = ["cfg(verus_only)", "cfg(kani)"] }`
  ([verus.md, Crate configuration](verus.md#crate-configuration)).
  `cfg(kani)` joined the root workspace's list (not `tor/`'s) with the
  first Kani harnesses on 2026-12-18 (D105;
  [dependencies.md](../dependencies.md#development-tools)).
- The block's comments say why in kyubi's terms: `missing_errors_doc` is
  re-enabled in source for `kyubi-core` and `kyubi-feature-api`;
  `print_stdout` because diagnostics go through tracing and the
  redactor; `string_slice` because `&s[..n]` on Matrix text panics
  inside a character.
- Every member has `[lints] workspace = true`, except the vendored
  `gpui_tokio` (below).
- CI and `just ci` run with `CARGO_BUILD_WARNINGS=deny`, never
  `-D warnings`.

### Per crate

A member cannot override inherited lints, so stricter levels go at the
crate root:

| Crate | Root attributes | Why |
|---|---|---|
| `kyubi-core`, `kyubi-socks` | `#![forbid(unsafe_code)]`, `#![warn(missing_docs, clippy::missing_errors_doc)]` | No unsafe ever; the core's API is read by every shell crate |
| `kyubi-core::layout` | `#![expect(clippy::semicolon_if_nothing_returned)]` on the module, and `#[expect(clippy::vec_init_then_push)]` on `util::one` | Unit functions that end in a `proof` block, and `vec!`, which the API-safety check rejects (verus.md, gotcha 9; M1, 2026-11-29) |
| `kyubi-feature-api` | `#![warn(missing_docs, clippy::missing_errors_doc)]` | The contract every feature module implements |
| `kyubi-net`, `kyubi-matrix`, `kyubi-settings` | `#![warn(clippy::expect_used, clippy::indexing_slicing)]` | They handle server and file input, where a panic is a remote crash |
| `kyubi-settings`, `kyubi-feature-api` | `#![warn(clippy::iter_over_hash_type)]` | They generate schemas and registries, whose order must not vary between runs |
| Crates with no planned FFI, including those that register through `inventory` (`kyubi-settings`, `kyubi-feature-api`, feature modules) | `#![forbid(unsafe_code)]` | Nothing may lower the level later; `inventory::submit!` compiles under it ([Q53](../open-questions.md#settled-by-a-test-or-prototype)) |
| `kyubi`, `kyubi-ui`, `kyubi-tor` | none: the workspace `deny` | Their planned platform calls ([Unsafe and platform calls](#unsafe-and-platform-calls)) need `#[expect(unsafe_code)]`, which `forbid` would refuse |
| `kyubi-platform` | none: the workspace `deny` | The exception D35 names (M2, 2026-11-30): each function that calls the OS carries `#[expect(unsafe_code)]`, and each `unsafe` block holds one operation with a safety comment |
| `kyubi-sqlite` | none: the workspace `deny` | The exception D631 names (2026-12-23), under the same rules as `kyubi-platform` |
| `kyubi-player` | none: the workspace `deny` | The exception D851 names (2026-12-26): the calls of its two C files, in `ffmpeg.rs` and `still.rs` alone |
| `kyubi`, `kyubi-tor` | `#![warn(dead_code_pub_in_binary)]` | Workspace-wide it false-fires on Cargo 1.100 under `--all-targets` (fixed in 1.101) |

Kyubi's reasons for lints the skill leaves off: `expect_used`
workspace-wide, because `.expect("... should ...")` is how kyubi states
an invariant; `rust_2024_compatibility`, because kyubi starts on 2024;
`missing_debug_implementations`, because a derived `Debug` is how tokens
and MXIDs reach logs.

### The vendored gpui_tokio

Copied from Zed with its notice and origin record and kept byte-close to
upstream ([dependencies.md](../dependencies.md#gpui_tokio-vendored)). It
gets an empty `[lints]` table, and in its `lib.rs`:

```rust
#![forbid(unsafe_code)]
#![allow(
    clippy::all,
    clippy::pedantic,
    reason = "vendored Apache-2.0 upstream; kept byte-close to Zed"
)]
```

The `forbid` line is a local change (Zed's file has no `unsafe` on
`main`, 2026-11-28), listed in its README.

### clippy.toml

One complete file at the root and a full copy in `tor/clippy.toml`, so
the blocking, socket and environment entries apply there too; entries
for crates `tor/` does not load are ignored, and clippy warns on an
entry whose crate is loaded but whose path does not resolve
([Q54](../open-questions.md#settled-by-a-test-or-prototype), settled by
the canary on 2026-11-29). Start from the skill's
[clippy.toml](../../.agents/skills/rust/references/lints.md#clippytoml)
and make these kyubi changes:

```toml
doc-valid-idents = ["MXID", "MXIDs", "JSONC", "GPUI", "Megolm", "Verus", "SOCKS5", ".."]

disallowed-methods = [
  # One network constructor (architecture boundary 3). Sanctioned site: kyubi_net::make_http_client.
  { path = "reqwest::Client::new", reason = "only kyubi-net builds HTTP clients", replacement = "kyubi_net::make_http_client" },
  { path = "reqwest::Client::builder", reason = "only kyubi-net builds HTTP clients", replacement = "kyubi_net::make_http_client" },
  # ... the skill's other reqwest entries, with "the network module" read as kyubi-net ...
  # Proxies (M4): Proxy::custom, Proxy::no_proxy and NoProxy::from_env, and the type reqwest::Proxy in disallowed-types.
  # matrix-sdk would build its own unproxied client. Sanctioned site: kyubi_matrix::account::build_client.
  { path = "matrix_sdk::Client::new", reason = "use kyubi_matrix::account::build_client, which always calls .http_client(..)" },
  { path = "matrix_sdk::Client::builder", reason = "use kyubi_matrix::account::build_client, which always calls .http_client(..)" },
  { path = "matrix_sdk::ClientBuilder::proxy", reason = "ignored once http_client is set; proxying lives in kyubi-net" },
  { path = "matrix_sdk::ClientBuilder::user_agent", reason = "ignored once http_client is set; the UA, matrix-sdk's own default, is set in kyubi-net (D23)" },
  # Room keys never move between accounts (D46); export and import are the user's own, one account at a time.
  { path = "matrix_sdk::encryption::Encryption::export_room_keys", reason = "only kyubi-matrix's key_export module, for the user's own export of one account" },
  { path = "matrix_sdk::encryption::Encryption::import_room_keys", reason = "only kyubi-matrix's key_export module, for the user's own import into one account" },
  { path = "matrix_sdk::Room::decrypt_event", reason = "only kyubi-matrix's key_pool module: a candidate under a KeyPoolPermit (D46), or the requester in its own client under an OwnReadPermit (D114), or an account's own fetched message (D690, D467, D893)" },
  { path = "matrix_sdk::Room::leave", reason = "also leaves every predecessor the room's creator named; only kyubi_matrix::account::membership, under a LeavePermit (D281)" },
  # Socket and DNS entries: reasons cite D6. GPUI's open_url and open_with_system:
  { path = "gpui::App::open_url", reason = "the browser hop leaves Tor; only the link opener, which asks the core for the account's network policy" },
  { path = "kyubi_platform::FoundBrowser::open", reason = "the browser hop leaves Tor; only the link opener, which asks the core for the account's network policy", allow-invalid = true },  # most crates do not depend on kyubi-platform
  { path = "tokio::runtime::Handle::block_on", reason = "panics inside a runtime and freezes the UI; use gpui_tokio" },
  { path = "jiff::tz::TimeZone::system", reason = "identifying; only kyubi-ui's display formatter" },
]
```

The `disallowed-types` reasons name `kyubi-net`, and the UDP entries
cite D6. The paths were read in source only in part (the `Encryption`
methods at the matrix-sdk-0.20.0 tag, the `gpui::App` methods for
gpui-pre 0.3.14); the first clippy run warns on any that does not
resolve.
[privacy-and-security.md](../privacy-and-security.md#the-one-http-client-constructor)
holds the authoritative list of network entries.

### Slow work goes through Tasks

What may take long is a job, and the interface runs a job with
`Workspace::run_job` (`crates/kyubi-ui/src/workspace/tasks/job.rs`),
which starts it, lists it in Tasks and ends it with its code
([D1360 to D1369](../architecture.md#decision-records)). Two checks hold
to that:

- a new `Command` of an account does not compile until `Command::pace`
  (`crates/kyubi-matrix/src/account/pace.rs`) says how it waits, and a
  job there names its `Stop`;
- `only_tasks_steers_a_job` in the inventory test fails when anything
  but `job.rs` calls `stopper()` in shipping code. A place that has to,
  since nobody can pause what it does, is listed there with its reason.
  A question or a check that somebody waits for takes its two ends from
  `unlisted()` in `job.rs`, and is listed there too.

### Sanctioned sites

Each sanctioned function carries
`#[expect(clippy::disallowed_methods, reason = "...")]`:

- **Client constructors** (the rule is decided, architecture boundary 3;
  the two sites are proposed details): in shipping crates, exactly
  `kyubi_net::make_http_client` and
  `kyubi_matrix::account::build_client` (its attribute sits on the
  private `build_client_telling`, which it and `login_password` share
  and which names each host to the log redactor). `kyubi-net` also puts
  `#![expect(clippy::disallowed_types, reason = "...")]` at its root. A
  third shipping site is a design change. The dev-only scripted-peer
  constructor in `kyubi-e2e-peer` and the automation endpoint's socket
  bind are sanctioned in
  [testing-and-automation.md](../testing-and-automation.md)
  ([privacy-and-security.md](../privacy-and-security.md#the-one-http-client-constructor)).
  `cleartext_http2` in `kyubi-net`'s `lib.rs` is built for the tests of
  the pings alone (D1170). `crates/wiremock`, the tests' mock server
  (D337), is exempt as a whole: the inventory test checks that only
  tests depend on it.
- **Room-key import**: only `kyubi-matrix/src/account/key_export.rs`,
  the user's own file import into one account (D1422). It writes the
  file of an export itself, so `export_room_keys` has no site. No code
  moves keys between accounts
  ([D46](../architecture.md#decision-records)). `clippy.toml` gives this
  reason for both since 2026-12-02.
- **Pooled decryption and the own read**: `Room::decrypt_event` only in
  `kyubi-matrix/src/key_pool.rs` (proposed): by a candidate under a
  `KeyPoolPermit`
  ([accounts-and-crypto.md](../accounts-and-crypto.md#which-accounts-are-asked)),
  and by the requesting account in its own client under an
  `OwnReadPermit` (KS-45, D114), and by an account in its own client for
  a replied-to message it fetched, once a key of its own came
  (`read_quoted`, D690), or for the type of an event that its search for
  messages to delete read (`read_type`, D467), or for the index of its
  own messages (`read_indexed`, D893). `clippy.toml` holds the entry
  since 2026-12-02 (path `matrix_sdk::Room::decrypt_event`), with the
  second use in its reason since D114 and the third since D690.
- **Requests to join**: `Client::knock` only in
  `kyubi-matrix/src/account/knocking.rs`, under the core's
  `KnockPermit`, which names the room and the reason
  ([D740](../architecture.md#decision-records)). The scripted peer of
  the end-to-end tests asks as another client would.
- **A room's encrypted state** (D1090): `Room::decrypt_event` too, by an
  account in its own client, in `read_own_state` of the same `key_pool`
  module.
- **Sending a room's state** (D1092): the SDK's three
  `Room::send_state_event` methods, and those of its own that call them
  for a name, a topic, a picture, pins and live locations, only in
  `kyubi_matrix::account::state_writes`, which asks the core whether the
  event leaves encrypted. The endpoint for the clear form is named there
  alone too, which `kyubi-e2e`'s inventory test checks. The scripted
  peer sends state as another client would, and the tests of pins hold
  what Kyubi sends against the SDK's own.
- **Attachment uploads** (since 2026-12-07): every SDK upload and
  attachment method (`Timeline::send_attachment`,
  `Timeline::edit_with_attachment`, `Room::send_attachment`,
  `RoomSendQueue::send_attachment` and `edit_with_attachment`, the
  gallery sends, `Media::upload` and `upload_preallocated`,
  `Client::upload_encrypted_file`, and the account's and a room's
  `upload_avatar`) only in `kyubi_matrix::account::attachments::upload`,
  which takes the core's `AttachmentPermit` by value with the send-as
  permit and the processed item, and, for the picture the account is
  shown with in one room and for a room's own, in `upload_own` beside
  it, which asks the core for that permit itself
  ([D469, D1264](../architecture.md#decision-records);
  [verification.md §17](../verification.md#17-attachment-decisions),
  AT-7). It takes the processed bytes; an `AttachmentSource`, which may
  name a path and which no lint can see, is caught by `kyubi-e2e`'s
  inventory test (`no_upload_path_lacks_the_attachment_permit`). Two
  dev-only exceptions upload eight bytes they made to test the
  transport: the leak probe's `account` and `wire.rs`'s header
  comparison.
- **Naming a received file again** (since 2027-01-02,
  [D1372](../architecture.md#decision-records)): a message with the
  `mxc://` address and key of a file the account received is made and
  sent only in `kyubi_matrix::account::same_file::send`, which takes the
  core's `SameFilePermit` by value with the send-as permit. Every other
  file goes through `attachments::upload`.
- **Sharing a room's keys** (since 2026-12-26): beside the attachment
  upload, `Client::upload_encrypted_file` and
  `Encryption::encrypt_and_send_raw_to_device` only in
  `kyubi-matrix/src/account/history_share.rs` (`send`), for a bundle of
  room keys under the core's `SharePermit`, which names the room and the
  person ([D1100](../architecture.md#decision-records)).
- **Decoding a file** (since 2026-12-25, D841, D850): the functions of
  `kyubi-media` that decode or parse one, `image`'s own and GPUI's. A
  received picture goes through `kyubi_decoder::Decoder`. The sites
  elsewhere are the decoders themselves (`kyubi-media`'s `decode.rs` and
  `animation.rs`), or read a file the user sends (`kyubi-media`'s
  `item.rs` and `process.rs`,
  `kyubi_matrix::account::attachments::picture`) or a PNG kyubi wrote
  itself (`kyubi-ui`'s `avatars.rs`). The font files of a theme are
  cleaned in the same process, by `kyubi_decoder::clean_font` (D1005).
  One reads received files: `file_facts.rs`, until its TODO.md item is
  done. `kyubi-e2e`'s inventory test lists every site.
- **A request past the SDK** (since 2026-12-26, D851):
  `matrix_sdk::HttpClient::raw` only in
  `kyubi_matrix::account::streams::asked`, for a file that plays while
  it is fetched, since the SDK gives an answer only whole. The client is
  the account's own, which `kyubi-net` made, and the request is the one
  the SDK sends, which a test compares.
- **Sockets that must fail** (since 2026-12-25, D850):
  `kyubi_platform::reach` tries to bind and connect one in the confined
  process.
- **Starting a process** (since 2026-12-25, D850, B863): shipping code
  that starts one holds `kyubi_platform::starting()` from before it
  makes the child's pipes until the child has started. No lint sees
  this.
- **The OS time zone** (proposed): only `kyubi-ui`'s display formatter.
  `impl TryFrom<SystemTime> for jiff::ZonedDateTime` reads it through a
  trait impl the list cannot catch, so review does. Built 2026-12-13:
  `kyubi_ui::workspace::labels::system_zone`, for a timeline row's
  accessible label, under an `#[expect]` naming this reason.
- **Decrypting an event in a test** (2026-12-23, dev-only): the `reads`
  of `kyubi-matrix/tests/device_block.rs`, by which an invented account
  shows whether it got the key of an invented message.
- **`open_url` and `open_with_system`** (proposed): only the link
  opener, which asks `kyubi-core` whether the account's network policy
  allows leaving through the browser. Built 2026-12-07:
  `kyubi_ui::workspace::link_opener::open_in_browser` calls `open_url`
  only on the core's `Confirm` (`link_action_for`). `open_with_system`
  is called once, by `workspace::commands::show_folder`, with the folder
  of the user's themes, which Kyubi made (2026-12-25)
  ([D6](../architecture.md#decision-records),
  [D16](../architecture.md#decision-records)). Since 2026-12-25 a link
  in a message goes through `link_opener::hand_over` instead, which
  calls `open_url` or `kyubi_platform::FoundBrowser::open` only when
  `kyubi-core`'s `link_browser::may_open` says so
  ([D900 to D902](../architecture.md#decision-records)).
- **Icons of installed browsers** (2026-12-26): `link_browsers.rs` of
  `kyubi-ui` decodes them in the interface's own process. They come from
  the programs on this computer, never from a message, so D841's rule
  for received media does not reach them. Its two functions carry the
  exception inside, as `#![allow]`.
- **Leaving a room** (D281, 2026-12-22): `Room::leave`, which follows
  the `predecessor` a room's creator wrote and leaves those rooms too,
  only in `kyubi_matrix::account::membership::leave`, under the core's
  `LeavePermit`. The same function sends the plain `/leave` request for
  every other room, and the inventory test
  (`a_room_is_left_in_one_place`) fails when a second file writes one.
  `LeaveSpaceHandle::leave` is called nowhere. Dev-only exception: the
  scripted peer's `kyubi_e2e_peer::Peer::leave`.
- **Dev-only network sites** (M4, 2026-12-01): the scripted-peer
  constructor `kyubi_e2e_peer::Peer::build_client`, and the fake SOCKS
  recorder's `connect` in `kyubi-e2e-peer/src/leak.rs`, which opens a
  socket only to an allowlisted loopback backend, and the
  fault-injecting relay's `connect` in `kyubi-e2e-peer/src/relay.rs`
  (M5, 2026-12-02), which opens one only to the loopback harness
  homeserver, and the `visit` of `kyubi-matrix/tests/adding.rs`, the
  `open` of `kyubi-net/tests/loopback.rs` (2026-12-22), a test's
  browser, which opens one only to the loopback listener of the login
  under test, and the `relayed` of `kyubi-matrix/tests/require_tor.rs`
  (2026-12-23), which opens one only to the mock homeserver.
- **Blocking waits with no executor**: `std::thread::sleep` in
  `kyubi-ctl` and in the T1b test's `pause`, and (2026-12-07) between
  two tries of a removal's directory deletion in
  `kyubi_matrix::account::removal`, which runs on a blocking thread of
  the runtime while the stopped account's SQLite connections close;
  (2026-12-23) between two tries of the lock of sealed settings in
  `kyubi_matrix::storage::account_settings`, for two seconds at most;
  and (2026-12-23) in a Windows test of `kyubi-platform` that plays the
  system waiting for a program before it sleeps; and (2026-12-26) on the
  thread that plays a file, which opens the way to PulseAudio with
  `futures_executor::block_on` (`kyubi-sound`'s `pulse.rs`), and in the
  player's own tests; and (2027-01-02) in a test of `kyubi-decoder` that
  waits for processes to end. Not network sites.
- **The Tor helper** (M4, 2026-12-01; D5): no lint exception, because
  neither call is on the list, but two designed sites. `kyubi-net`'s
  supervisor (`kyubi_net::tor`) starts the helper process, only the
  binary beside the running executable, with an empty environment, and
  `kyubi-tor` binds its SOCKS listener on `127.0.0.1` alone. The helper
  opens no outgoing socket itself: arti does, inside the helper's
  process, which is inventory row 6. Its one `TorClient::builder()`, in
  `tor/kyubi-tor/src/tor.rs`, builds the Tor client and no HTTP client;
  `crates/kyubi-e2e/tests/inventory.rs` lists that file for the
  `Client::builder()` text. The harness may start another helper binary
  only through `kyubi-net`'s `helper-override` feature (D45).
- **A freeze on purpose** (2027-01-01; D1160): `thread::sleep` in
  `stall_on_purpose` of `kyubi-automation`, which blocks the window's
  thread because that is what `kyubi-ctl stall` asks for.

`crates/kyubi-e2e/tests/inventory.rs` holds this list as data and fails
on any `#[expect]` or `#[allow]` of `clippy::disallowed_methods` or
`clippy::disallowed_types` that is not on it, on a client constructor or
outgoing socket in any other file, and on an egress inventory row whose
code path does not exist
([privacy-and-security.md](../privacy-and-security.md#rows-with-a-code-path)).

### Files kyubi writes

Nothing of received media is on disk in the clear but what the user
saves ([D637](../architecture.md#decision-records)). So the same test
lists every source file outside the tests that makes or writes a file
(`WRITERS`), with what it writes, and fails on one that is not listed. A
new writer goes there in the same change, and a reviewer reads its
reason. Not listed but refused by `clippy.toml`: matrix-sdk's
`Media::get_media_file`, which writes the decrypted file to a temporary
directory. What a dependency writes by itself no list shows; the test
`media_on_disk` of `kyubi-matrix` looks for that on the disk.

A canary outside `kyubi-net` calls `reqwest::Client::new()` and CI
asserts clippy rejects it
([testing-and-automation.md, layer 2](../testing-and-automation.md#2-lints)).

### Running and what is unchecked

```sh
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --all-features --locked -m tor/Cargo.toml
CARGO_BUILD_WARNINGS=deny cargo doc --workspace --no-deps --locked
CARGO_BUILD_WARNINGS=deny cargo doc --workspace --no-deps --locked -m tor/Cargo.toml
```

Tested 2026-11-29: clippy and rustc lints reach code inside `verus!`,
and the table passes on it; only under `cargo verus verify` does
`missing_docs` fire on the methods `verus!` adds to `pub` enums, so
`just verify` runs with warnings at `warn`
([Q56](../open-questions.md#settled-by-a-test-or-prototype)). A
disallowed path for a crate the linted crate does not load is silent,
and one for a loaded crate that does not resolve warns, so feature-gated
entries carry `allow-invalid`
([Q54](../open-questions.md#settled-by-a-test-or-prototype)). Untested:
whether `--all-features` stays safe if GPUI's platform features turn out
mutually exclusive (then lint each set separately).

## Unsafe and platform calls

The skill's unsafe policy applies (**proposed**): `unsafe_code = "deny"`
in both workspace blocks, `#![forbid(unsafe_code)]` at the roots listed
under [Per crate](#per-crate), and each exception in one module named
for what it wraps (`platform::windows`), one unsafe operation per block
with a `// SAFETY:` comment and
`#[expect(unsafe_code, reason = "...")]`.

The exception list. Adding a row is a design change and goes in the
commit with its reason:

| Crate | Unsafe allowed for | Design |
|---|---|---|
| `kyubi-platform` | `WerAddExcludedApplication` on Windows; `prctl(PR_SET_DUMPABLE, 0)` on Linux; setting and checking the owner-only ACL on kyubi's directories on Windows, including, in development builds, the isolated root's `automation` directory, whose ACL the discovery file inherits; starting a child process with an explicit inherited-handle list (`kyubi-ctl launch`); the parent's console and the dialog for a refused start, for the windowed release build (`AttachConsole`, `MessageBoxW`; 2026-12-17); the lock that keeps a second kyubi off a data directory (D790, `std`'s safe `File::try_lock`, here because `kyubi-ctl` asks it too); the locked pages that hold keys (`mmap`, `mlock` and `madvise` on Unix, `VirtualAlloc` and `VirtualLock` on Windows; D639, 2026-12-25); reading the host name and the OS user name for the device rename's check (`GetComputerNameExW` and `GetUserNameW` on Windows, `gethostname` and `getpwuid_r` on Unix; M6, 2026-12-12); the taskbar button's picture and flashing on Windows (`ITaskbarList3::SetOverlayIcon`, `FlashWindowEx`, and a window subclass that hears `TaskbarButtonCreated`; 2026-12-23) | [D832](../architecture.md#decision-records), [crash dumps](../privacy-and-security.md#crash-dumps), [file permissions](../privacy-and-security.md#file-permissions), [keys in memory](../privacy-and-security.md#keys-in-memory) |
| `kyubi-sqlite` | `sqlite3_auto_extension`, `sqlite3_db_filename` and `sqlite3_key_v2`, which `rusqlite` has no safe form of, and the function SQLite calls for each new connection (2026-12-23) | [the SDK's databases](../privacy-and-security.md#the-sdks-databases), [D631](../architecture.md#decision-records) |
| `kyubi-player` | the five functions of `c/player.c`, which with `c/still.c` alone calls FFmpeg, and the function through which that asks for bytes, in the module `ffmpeg`, and the two of `c/still.c`, in the module `still` (2026-12-26). They run only in the confined program, never in kyubi | [D851](../architecture.md#decision-records) |
| `kyubi-platform`, `confined.rs` | starting the decoding process with nothing but its two pipes, confining it (a restricted token, an integrity level, a job and mitigations on Windows, `seccomp` and `setrlimit` on Linux, a sandbox profile on macOS) and its attempts at what must fail (`confined.rs`, D850) | [received media](../privacy-and-security.md#received-media) |
| `kyubi-platform`, `stack.rs` | reading which functions another thread is in: on Windows `SuspendThread`, `GetThreadContext`, a copy of its stack, `ResumeThread` and the walk over the copy (`RtlLookupFunctionEntry`, `RtlVirtualUnwind`); on Unix a handler of `SIGURG` in which the thread walks its own stack (`sigaction`, `tgkill`); and which program file an address is in (`GetModuleHandleExW`, `dladdr`; 2027-01-01) | [D1160](../architecture.md#decision-records), [reports](../privacy-and-security.md#reports-of-freezes-and-crashes) |
| `kyubi-platform`, for the window's look | What Windows 11 draws behind a see-through window (`DwmSetWindowAttribute`, `DwmExtendFrameIntoClientArea`; 2026-12-26) | [D1001](../architecture.md#decision-records) |
| `kyubi-tor` | `prctl(PR_SET_DUMPABLE, 0)` on Linux | [crash dumps](../privacy-and-security.md#crash-dumps) |
| `kyubi-ui` | `SetWindowDisplayAffinity` on Windows, in the `cfg(windows)` module `kyubi_ui::capture::platform` (built, M4, 2026-12-01; D42); platform clipboard calls that mark secret copies, and that make a plain copy whose outcome is known (`kyubi_ui::clipboard`, 2026-12-15), in the `cfg(windows)` module `kyubi_ui::secret_clipboard::platform` (built, M6, 2026-12-07; Q40) | [screen capture](../privacy-and-security.md#screen-capture), [clipboard](../privacy-and-security.md#clipboard) |

- **Binding crate.** `windows` ^0.62, the major gpui-pre 0.3.14 uses, in
  `kyubi-platform` ([D35](../architecture.md#decision-records), from
  [Q28](../open-questions.md#for-the-user)). It adds no crate, and a
  feature added to it unifies with GPUI's. `kyubi-platform` is the crate
  the exception table names; every other crate reaches the calls through
  its safe functions. The choice is recorded in
  [dependencies.md](../dependencies.md#shared-crates-without-an-owner-in-the-crate-map).
- **Native window handle.** Whether `gpui-pre` 0.3.14 exposes
  `HasWindowHandle` for `SetWindowDisplayAffinity` is
  [Q39](../open-questions.md#settled-by-a-test-or-prototype); custom
  clipboard formats are
  [Q40](../open-questions.md#settled-by-a-test-or-prototype).
- **`inventory` under `forbid`**
  ([Q53](../open-questions.md#settled-by-a-test-or-prototype)).
  `inventory::submit!` (D10, and every `#[derive(Setting)]` through
  `kyubi-settings-macros`) expands unsafe code into the calling crate.
  It builds under `#![forbid(unsafe_code)]` (Q53, 2026-11-29, Windows):
  rustc does not report unsafe code inside another crate's macro
  expansion. Registering crates therefore carry `forbid`. If Linux or
  macOS CI disagrees, the crate drops to `deny` and says why at its
  root.

## Formatting, naming and comments

### Formatting

- **rustfmt** keeps its defaults with the skill's three-line
  `rustfmt.toml` at the root, which covers `crates/` and `tor/`; its
  `newline_style` matches `.gitattributes`' `* text=auto eol=lf`. Run it
  from the pinned stable toolchain only: nightly rustfmt is a second
  toolchain, which D1 rules out. Research:
  [rust-formatting-style.md](../research/rust-formatting-style.md).
- **verusfmt 0.7.4** formats inside `verus!` through `cargo verus fmt`,
  which sends every other package to rustfmt. Its `--edition` defaults
  to 2021; the recipes below pass 2024, which the verified crates use
  ([Q55](../open-questions.md#settled-by-a-test-or-prototype), answered
  2026-11-29). It is installed on the development machine
  ([verus.md, Commands](verus.md#commands)).
- **Tombi** 1.11.3, run as `uvx tombi@1.11.3`, would format TOML;
  Markdown stays rumdl's job
  ([AGENTS.md, Markdown](../../AGENTS.md#markdown)). It is not in the
  recipes yet: adopting it reformats every manifest, which is its own
  change.

The Rust part of the `fmt` and `fmt-check` recipes M0 added (the
justfile runs `sh`; the Tombi lines are the plan above, not in the
justfile). `--all` is needed: without it `cargo verus fmt` skipped
`kyubi-ctl`, which is not a default member (tested 2026-11-29):

```just
fmt:
    cargo verus fmt --all -- --edition 2024
    cargo verus fmt --all --manifest-path tor/Cargo.toml -- --edition 2024
    uvx tombi@1.11.3 format --offline
    {{ rumdl }} fmt .
    just sync-skills

fmt-check:
    verusfmt --version | grep -q ' 0.7.4' || (echo 'verusfmt 0.7.4 required' >&2; exit 1)
    cargo verus fmt --check --all -- --edition 2024
    cargo verus fmt --check --all --manifest-path tor/Cargo.toml -- --edition 2024
    uvx tombi@1.11.3 format --check --offline
```

Never drop the rumdl and `just sync-skills` steps from `fmt`, or
`md-check` and `skills-check` from `ci`: the next `just ci` would fail
on skill drift. How `ci` composes the rest is in
[Tooling, commands and CI](#tooling-commands-and-ci).

### Naming

- Crate names are hyphenated (`kyubi-core`), their paths underscored
  (`kyubi_core`), and both lowercase everywhere, prose in code font
  included ([AGENTS.md](../../AGENTS.md)).
- Use the [glossary](../architecture.md#glossary)'s words: `Panel`,
  never `Pane`; `Scope`, never `Level` or `Profile` for a scope;
  `Account` for a local account, never `Session`; `TimelineRow` for a
  row and *entry* for a room-list item. GPUI actions are
  `namespace::Name`. Acronyms are one word: `AcctId`, `MxcUri`.
- **Spelling** (**proposed**): identifiers use the ecosystem's American
  spelling (`Color`, `serialize`), so kyubi's names agree with GPUI's
  and std's; comments, doc comments and messages use the repository's
  British spelling (`behaviour`, `licence`), as the design documents do.
  Optional detector: typos-cli 1.52.2 with a root `_typos.toml` holding
  `[default] locale = "en-gb"` and `[type.rust] locale = "en"` (the
  per-type split is inferred from typos' reference); add it to `just ci`
  only once it runs clean.
- No `prelude` modules of kyubi's own.

### Comments and doc comments

- A `TODO` comment links the TODO.md item or Q-number it belongs to. No
  identifiers, versions or dates in code comments; those go in the
  design documents, which carry dates.
- A doc comment on a type that implements a design names the design
  document and section, and links kyubi types as intra-doc links
  (``[`AccountHandle`]``).
- A field of a `#[derive(Setting)]` struct is end-user text: its doc
  comment becomes the setting's description in the settings UI and in
  editors' hovers on JSONC, YAML and TOML files
  ([configuration.md, Setting metadata](../configuration.md#setting-metadata)).

## Manifests and profiles

Manifest conventions (**proposed**), following the skill's `style.md`:

- The root `Cargo.toml` is a virtual manifest with `resolver = "3"`.
  `[workspace.package]` holds `edition = "2024"`,
  `rust-version = "1.100"`, `publish = false` and
  `license = "GPL-3.0-or-later"`
  ([D21](../architecture.md#decision-records)); `tor/Cargo.toml` repeats
  it. The vendored `gpui_tokio` keeps `Apache-2.0`.
- cargo-deny checks kyubi's own crates against the licence allow-list
  like any other. The skill's earlier
  `[licenses] private = { ignore = true }` is superseded
  ([dependencies.md, cargo-deny](../dependencies.md#cargo-deny)).
- `kyubi-core` and `kyubi-socks` depend on `vstd` alone, at the exact
  pin in [verus.md, Pins](verus.md#pins); anything else there is a
  design change.
- An `.editorconfig` is **proposed**, with contents to be settled when
  it is added.

The release profile, root manifest only (Cargo ignores `[profile.*]` in
members):

```toml
[profile.release]
debug = "line-tables-only"   # symbolized crash backtraces for the local crash report
lto = "thin"
codegen-units = 1
# panic stays "unwind": account actors are supervised through JoinError. Never "abort".
overflow-checks = true       # a missed checked_* stops one supervised task instead of wrapping

[profile.dev.package]
taffy = { opt-level = 3 }    # GPUI layout (a gpui 0.3.0 dependency); Zed does the same
resvg = { opt-level = 3 }
tiny-skia = { opt-level = 3 } # with usvg: a received SVG has two seconds (D930)
usvg = { opt-level = 3 }
```

No GPUI crate needs a profile override. `gpui_renderer_d3d11` 0.3.0
compiles its HLSL shaders into the binary in every profile, so a binary
built elsewhere, such as the CI automation build `just ctl-fetch`
installs, opens its window ([D137](../architecture.md#decision-records),
superseding D86's override for `gpui-pre-windows`, whose debug builds
read the shaders from the build machine's cargo registry at run time).

The development profile takes the Cargo book's advice that the skill's
`tooling.md` quotes: `debug = "line-tables-only"` for kyubi's crates and
`debug = false` for `[profile.dev.package."*"]`. With full debug info
the first root build ran the development machine out of disk. Whether
`tor/` repeats this profile is not designed; it is its own workspace
root, so the root's profile does not apply to it (inferred from Cargo's
rule that only the workspace root's profiles count).

### Copyright and licence notices

**Decided** with the owner on 2026-11-29 (D21). Kyubi follows the REUSE
specification: every file states its copyright and licence in a form
tools can read.

- **Rust sources** start with:

  ```rust
  // SPDX-FileCopyrightText: 2026 The Kyubi contributors
  // SPDX-License-Identifier: GPL-3.0-or-later
  ```

  The year is the year the file was created. It is not bumped on every
  edit.

- **Adapted files** keep their original `SPDX-FileCopyrightText` (or
  copyright line) and licence identifier. If kyubi changed the file,
  kyubi's own `SPDX-FileCopyrightText` line goes below the original
  ones. The origin comment (crate, commit, path) follows the notices. A
  file adapted from AGPL code keeps `AGPL-3.0-or-later`.

- **Manifests**: `license = "GPL-3.0-or-later"` through
  `[workspace.package]`. The vendored `gpui_tokio` keeps `Apache-2.0`
  and its original notice.

- **Other files**: configuration, documentation and generated files are
  covered by one `REUSE.toml` at the root rather than per-file headers.
  The licence texts live in `LICENSES/` (`GPL-3.0-or-later.txt`, plus
  one per licence of vendored or adapted code), as REUSE expects. The
  root `LICENSE` stays for readers and for forges that look for it.

- **Checking**: `uvx reuse@6.3.0 lint` (reuse 6.3.0, released
  2026-10-30, checked on PyPI 2026-11-29) runs in `just ci` from M0 on.
  It fails on a file with no notice or an unknown licence. Pin the
  version in the justfile, as rumdl's is.

- **No personal names** in any notice
  ([AGENTS.md](../../AGENTS.md#rules-that-bind-from-the-first-line-of-code)).

## Dependencies

The procedure is the skill's `dependencies.md`; the record is
[dependencies.md](../dependencies.md). A dependency change is one
commit: manifest, lockfile and its row in dependencies.md.

### Before adding a crate

Kyubi's bars, on top of the skill's table:

- **Version**: match the major that matrix-sdk 0.20 resolves, to keep
  the graph deduplicated. The skill's
  [libraries.md, rule 2](../../.agents/skills/rust/references/libraries.md#three-rules-that-override-habit)
  lists matrix-sdk 0.20's requirements as of 2026-11; check them against
  the lockfile once it exists.
- **Licence**: on the provisional allow-list in
  [dependencies.md, cargo-deny](../dependencies.md#cargo-deny), which
  follows D21; never GPL-2.0-only.
- **MSRV**: at or below 1.100.
- **Publisher**: a single-publisher crate on a sensitive path gets the
  scrutiny D137 gives `gpui-pre-macros`
  ([source checks](../dependencies.md#gpui-releases-source-checks)).
- **Links**: a crate with a `links` value that collides across the
  workspaces is the reason `tor/` exists; check which workspace it may
  enter ([D5](../architecture.md#decision-records)).
- **Network**: nothing reaches the network except through `kyubi-net`. A
  crate that brings its own HTTP client or reads proxy settings is
  rejected.
- **Avoid-list crates already in the graph.** GPUI and gpui-component
  pull in crates the skill says to avoid (chrono, rand 0.9, parking_lot,
  log, instant, paste and others; the full list is the skill's
  [libraries.md, rule 1](../../.agents/skills/rust/references/libraries.md#three-rules-that-override-habit)).
  Kyubi cannot remove them, and kyubi's own crates do not add them. No
  `smol` and no `log` in kyubi code.

### Crate choices this file records

Kyubi's usage notes for crates in the domain choices. The HTML,
binary-cache and file-log rows are not yet in dependencies.md's tables
and are **proposed**; the keyring and UUID crates are in
[dependencies.md](../dependencies.md#shared-crates-without-an-owner-in-the-crate-map),
and only the usage notes are added here:

| Domain | Choice | Kyubi note |
|---|---|---|
| HTML (`formatted_body`) | `ruma-html` 0.10 (`ruma_html::Html::parse`), already in the graph through matrix-sdk-ui 0.20's ruma `html` feature (html5ever 0.39) | Parse only: the core's sanitizer decides, so `Html::sanitize` is not the policy ([verification.md, 16](../verification.md#16-rich-text-sanitizer)). `parse` logs parse errors at `debug`, which the default `warn` filter for `ruma*` hides. Never `scraper`, `ammonia` or a direct `html5ever` |
| Markdown (composer) | `comrak` 1.4 without its default features (D180, 2026-12-21; this row had proposed matrix-sdk's `markdown` feature), in `kyubi_matrix::markdown` alone: it writes sanitizer tokens from the tree and never calls comrak's own HTML output | Received plain text is never parsed as Markdown ([ui-and-keyboard.md](../ui-and-keyboard.md)). Walk the tree with `traverse()`, never recursively: a draft can nest thousands deep |
| OS keyring | `keyring-core` and the store crates in [dependencies.md](../dependencies.md#shared-crates-without-an-owner-in-the-crate-map); `keyring_core::mock` in tests | `kyubi-matrix` calls `keyring_core::set_default_store` once at startup. Stores may not handle one credential from several threads reliably (keyring-core's docs), so each account's entries go through its actor and `spawn_blocking`. keyring-core logs through `log`, which reaches the redactor through `LogTracer` |
| Binary caches | `rmp-serde` 1.3.1, already in the graph | `kyubi-core` has no serde |
| UUID | `uuid` `v4` for `acct-id`s; `v7` for sortable cache keys if needed | |
| File logs | `tracing-appender`, if file logs ship (`advanced.logs.to_file`) | [Logging](#logging) |
| Async | tokio's runtime and GPUI's executor, nothing else | |

### Lockfiles and the cooldown

- Both `Cargo.lock` files are committed and CI builds with `--locked`.
  Exact pins and the no-patch rule are in
  [dependencies.md, Lockfiles and pins](../dependencies.md#lockfiles-and-pins);
  the cadence per family is in
  [Bump cadence](../dependencies.md#bump-cadence).
- **The first resolve meets the publish-age cooldown**
  (`global-min-publish-age = "7 days"`, the skill's `tooling.md`). As of
  2026-11-28 several required versions were under seven days old:
  matrix-sdk, matrix-sdk-ui and matrix-sdk-test 0.20.0 (2026-11-25),
  gpui-pre 0.3.14 and gpui-component and gpui-base 0.11.0 (2026-11-23),
  and vstd `0.0.0-2026-11-22-0344` (2026-11-22); clap, interprocess,
  xa11y and xcap were published in the seven days before 2026-11-29
  ([dependencies.md](../dependencies.md#dev-only-crates-automation-and-end-to-end-tests)).
  The `=` pins get no exemption, so resolution should fail (inferred).
  It did fail, so the first lockfiles were made with
  `CARGO_RESOLVER_INCOMPATIBLE_PUBLISH_AGE=allow cargo generate-lockfile`,
  followed by `cargo update -p <name>@<version>` under the default
  `deny` for every package younger than seven days. `allow` alone takes
  the newest version of everything, and the second step moves each
  package back that the pins do not force
  ([dependencies.md, The first lockfiles](../dependencies.md#the-first-lockfiles)).
  Do each weekly `gpui-pre` or `vstd` bump the same way, and say so in
  the commit body.

### deny.toml

One `deny.toml` at the root, designed in
[dependencies.md, cargo-deny](../dependencies.md#cargo-deny); edit that
design and the file together. Two facts for writing it the first time:

- RUSTSEC-2026-0543 (chrono), RUSTSEC-2024-0384 (instant) and
  RUSTSEC-2024-0436 (paste) all arrive through GPUI and gpui-component.
  If the advisory scope reports them, ignore each with a reason and an
  expiry.
- Beyond the notify and syn duplicates dependencies.md names, rand,
  getrandom and parking_lot are already known duplicates for the skip
  list.

### Looking things up

- Before the workspace exists, read a crate's API on docs.rs at the
  version dependencies.md names; afterwards, read the locked source with
  kyubi's feature set
  ([How to check a version claim](../dependencies.md#how-to-check-a-version-claim)).
- The research records are frozen evidence from 2026-11-28. For crate
  choices start at [rust-libraries.md](../research/rust-libraries.md);
  the rest are under [Sources](#sources).
- No search makes `OlmMachine` callable: it is `pub(crate)` on `Client`
  in matrix-sdk 0.20. The key pool needs only public `Room` calls
  ([D46](../architecture.md#decision-records)). The crates.io `gpui`
  0.2.2 is not what kyubi builds on
  ([D2](../architecture.md#decision-records)), so its docs mislead.
- Settings files are edited through `toml_edit` and `jsonc-parser`'s
  CST, never by re-serializing
  ([configuration.md, Lossless editing](../configuration.md#lossless-editing)).
  YAML files are never written: `yaml-edit` failed the lossless test
  ([Q8](../open-questions.md#settled-by-a-test-or-prototype)).

## Logging

The design is [D22](../architecture.md#decision-records) (**proposed**)
and
[privacy-and-security.md, Logs and the verified redactor](../privacy-and-security.md#logs-and-the-verified-redactor);
the redactor in `kyubi-core` is to be proved, not yet verified. What an
implementer needs:

- **Subscriber.** Only the `kyubi` binary installs one: kyubi's own JSON
  Lines layer on tracing-subscriber's `registry`. `kyubi-tor` installs a
  minimal one that writes to stderr. No `log` and no `println!` for
  diagnostics in kyubi code.
- **Event names** come from a `log_events` module per crate: a constant
  per event with its name, level and field names and types, passed as
  `name:`. The macro or table type that declares them is settled with
  the first logging code
  ([testing-and-automation.md, layer 7](../testing-and-automation.md#7-log-event-names)).
  A change that adds, renames or removes an event updates the pinned
  list in the same commit.
- **Per-account spans.** Each account actor runs inside one span
  carrying `acct`. `acct` is the field name everywhere; its value is
  `AcctId`'s `Display`. The log view and the per-account files key on
  it; a record without `acct` lands in the application file. Spans do
  not follow `tokio::spawn` or futures sent across `gpui_tokio`, so pass
  them with `.in_current_span()`. Code acting for two accounts (the
  key-pool coordinator) opens a span per side.

| A field may hold | A field never holds |
|---|---|
| `acct-id`, `PanelId`, `NodeId`, interned row numbers | MXIDs, room IDs, aliases, event IDs, `mxc://` URIs, homeserver names |
| Counts, sizes, durations, status codes, retry numbers | Tokens, `Authorization` values, SOCKS credentials, keys, passphrases |
| Static step names | Message bodies, display names, topics, any user-written text |
| Variants of kyubi's own error types | `to_string()` of a foreign error chain |

- **Levels** ([D770](../architecture.md#decision-records)): the table in
  `kyubi-matrix`'s `log_events.rs` decides. In short, `error` for what
  stopped or was lost for good, `warn` for every other failure and every
  safety refusal, `info` for changes of state and what the user did that
  lasts, `debug` for the steps of ordinary work, `trace` for the items
  inside one. What repeats while kyubi is merely used is never `info`.
  An event that reports an outcome is declared with two levels
  (`debug|warn`) and emitted through `log_events::ended!`.
- **What an event says** ([D771](../architecture.md#decision-records)):
  a failure has `why`, and `status` and `code` where the homeserver
  answered, all from `kyubi-matrix`'s `fault.rs`. A command that answers
  the UI with less than it knows logs the rest with `fault::failed`,
  `fault::failed_by` or, for a request with a time limit,
  `fault::in_time`. An event about a room has the room's number in
  `room`. A `map_err(|_| ..)` over a request or a write that logs
  nothing is a defect.
- **Default filter** (**proposed**): `info` for kyubi's crates; `warn`
  for `matrix_sdk*`, `ruma*`, `reqwest`, `hyper*` and `gpui*`. It comes
  from the `advanced.logs.filter` setting, the `--log-filter` flag over
  it, and `RUST_LOG` in development builds only
  ([D34](../architecture.md#decision-records)); no filter disables the
  redactor. `env-filter` is the tracing-subscriber feature it needs.
- **The helper.** arti in `kyubi-tor` already uses `safelog`; kyubi
  redacts the helper's stderr anyway.
- **Panics** go through the hook of `kyubi`'s `reports` to a local,
  encrypted report
  ([reports of freezes and crashes](../privacy-and-security.md#reports-of-freezes-and-crashes)),
  which keeps a message only where it is a fixed text; panic messages
  are static.
- **Tests.** The sentinel-body test and the redactor-corpus test are
  required for any change to the log pipeline (proposed).

## Testing

The boundary is decided: GPUI's deterministic test dispatcher does not
run tokio tasks, so view tests use `FakeAccount` behind `AccountHandle`,
and `kyubi-matrix` is tested under `#[tokio::test]` against a mock
homeserver
([runtimes and threads](../architecture.md#runtimes-and-threads)). The
layers, commands and CI are designed in
[testing-and-automation.md](../testing-and-automation.md); research is
[rust-tooling-testing.md](../research/rust-tooling-testing.md).

| Code | Tests live in | Harness |
|---|---|---|
| `kyubi-core` | The consuming shell crate, never `kyubi-core` itself, so `vstd` stays its only dependency, dev-dependencies included ([verification.md](../verification.md#property-tests-in-the-shell)) | `#[test]`, proptest |
| `kyubi-socks` | `kyubi-tor` | `#[test]`, proptest, a fuzz target on `feed` |
| `kyubi-settings` | In-crate units; `tests/it/` for file round trips | `#[test]`, proptest, insta, fuzz, Kani |
| `kyubi-net`, `kyubi-matrix` | In-crate; `tests/it/` for mock-homeserver flows | `#[tokio::test]`; Kani in `kyubi-net` |
| `kyubi-ui`, feature-module views | In-crate | `#[gpui::test]` with `FakeAccount` (the gpui skill) |

- **`FakeAccount: AccountHandle`** is the model fake: scripted room-list
  and timeline batches, send results and status values, and a record of
  every command the view sent. Assert on the recorded commands; with two
  fake accounts, only the focused panel's account gets typing and
  receipts (D11).
- **Mock homeserver.** In `kyubi-matrix/Cargo.toml`, `matrix-sdk` with
  `features = ["testing"]` and `matrix-sdk-test` (0.20.0, the same
  release) as dev-dependencies only. Actor tests build their `Client`
  through kyubi's real path, `make_http_client` then `build_client`,
  pointed at the mock's URI with a `direct` client;
  `server.client_builder()` would test matrix-sdk, not kyubi. The E2EE
  exception and the rest are in
  [Mock homeserver through kyubi's own constructor](../testing-and-automation.md#mock-homeserver-through-kyubis-own-constructor).
  The mock binds plain-HTTP loopback and cannot stand in for the SOCKS
  bridge; Tor paths are tested against `kyubi-tor`'s fixtures and the
  fake SOCKS recorder. Each capability tier gets its own server
  ([features-and-mscs.md](../features-and-mscs.md)).
- **Property tests.** Add every counterexample a property test finds as
  a fixed `#[test]` regression case; `proptest-regressions/` seed files
  are gitignored and not committed
  ([layer 5](../testing-and-automation.md#5-property-and-model-based-tests)).
- **Snapshots** redact `acct-` UUIDs and the redactor's keyed-hash tags
  as well as the event IDs, timestamps and ports in
  [layer 6](../testing-and-automation.md#6-snapshot-tests).
- **Kani harnesses** (D105, D109). Shell code that meets the criteria in
  [testing-and-automation.md §9](../testing-and-automation.md#9-bounded-model-checking-with-kani)
  gets a harness in the change that writes or changes it: a
  `#[cfg(kani)] mod model_check` beside the code (never in a file the
  fuzz workspace includes by `#[path]`, such as `kyubi-net`'s
  `tor/line.rs` or `kyubi-ui`'s `html.rs`, whose crate declares no
  `cfg(kani)`), with each harness's doc comment stating its property and
  bound. A crate's first harness adds the crate to `scripts/kani.sh`.
  Kani 0.68.0 runs only on Linux CI (`kani.yml`, nightly and
  `workflow_dispatch`) with its own pinned nightly, so code under a
  harness must also build on `nightly-2026-08-21`
  ([dependencies.md](../dependencies.md#development-tools)); locally
  `just kani` prints `SKIPPED`. Try a new harness alone first: push the
  branch and run
  `just gh workflow run kani.yml --ref <branch> -f crate=<crate> -f harness=<module>::model_check::<name>`,
  since one harness that runs its runner out of memory ends the whole
  crate's run without a verdict. Set its unwind to what the input allows
  (§9's results). The skill's
  [Kani section](../../.agents/skills/rust/references/testing.md#bounded-model-checking-with-kani)
  says how to write one.
- **No loom.** Kyubi plans no hand-written synchronization primitive,
  which is what loom tests.
- **Isolation.** Every test account gets its own store directory. The
  property, fuzz and privacy tests are in layers
  [5](../testing-and-automation.md#5-property-and-model-based-tests),
  [8](../testing-and-automation.md#8-fuzzing),
  [11](../testing-and-automation.md#11-the-network-leak-harness) and
  [12](../testing-and-automation.md#12-what-kyubi-presents-on-the-wire).

## Security review

The threat model, the Tor design and the at-rest design are in
[privacy-and-security.md](../privacy-and-security.md), which wins over
the skill.

- **When.** Run the skill's security pass on any diff in `kyubi-net`,
  `kyubi-matrix`, `kyubi-tor`, the account registry, keyring code, the
  log setup, a build script, or any `unsafe`. Walk the
  [pitfalls checklist](../privacy-and-security.md#pitfalls-checklist) as
  part of it.
- **Secrets** in kyubi: store keys (D14), the serialized session with
  access and refresh tokens, SOCKS credentials, recovery keys and
  passphrases, typed passwords, and the per-run key of the redactor's
  keyed-hash tags. They reach `kyubi-tor` only over its stdin, and
  keyring entries are named by `acct-id`
  ([secrets in memory](../privacy-and-security.md#secrets-in-memory)).
- **Untrusted input.** Matrix identifiers go through the core's verified
  parsers. `formatted_body` HTML goes through `ruma-html`'s parser into
  the core's sanitizer and kyubi's span model, which is fuzzed and
  property-tested. File and directory names come from `acct-id`s and
  fixed names (D23).
- **Build scripts.** `kyubi-settings-macros` is deterministic, does no
  I/O, and its output depends only on its input tokens; it reports
  errors with `syn::Error::into_compile_error`, never a panic. The
  crates allowed to run a build script are `deny.toml`'s `[bans.build]`
  allow-list (134 in the first lockfiles,
  [Q57](../open-questions.md#settled-by-a-test-or-prototype)); a new one
  fails `just deny` until it is reviewed and added.
- **Supply chain.** `gpui-pre` is republished weekly by one crates.io
  account without trusted publishing (D2): before a public release,
  check the snapshot against Zed with cargo-vet or by hand, or move to a
  pinned Zed revision
  ([Q4](../open-questions.md#settled-by-a-test-or-prototype)).

## Windows

- **Windows is the first development platform.** Rust work is done only
  when its builds and checks pass for both workspaces on Windows
  ([TODO.md, *Workspace*](../../TODO.md#workspace)). The machine's state
  is in [AGENTS.md, The toolchain](../../AGENTS.md#the-toolchain) and
  [dependencies.md, Windows](../dependencies.md#windows-msvc-build-tools-and-native-code),
  including NASM ([Q29](../open-questions.md#for-the-user), installed)
  and linker shadowing.
- **Line endings.** The repository pins LF in `.gitattributes`
  (`* text=auto eol=lf`).
- **Shells.** Agents here have Git Bash and PowerShell 7.
  `CARGO_BUILD_WARNINGS=deny cargo ...` is POSIX syntax; in PowerShell
  set `$env:CARGO_BUILD_WARNINGS = 'deny'` first. The justfile's recipes
  run under `sh`. Pass JSON and long text through a file or stdin where
  a tool accepts them, as `kyubi-ctl` is designed to
  ([testing-and-automation.md, Subcommands](../testing-and-automation.md#subcommands)).
- **Paths.** Directory roots come from `kyubi-core`'s directory decision
  over `directories`' `ProjectDirs`, `--data-root` and, in development
  builds only, `KYUBI_DATA_ROOT`
  ([D26](../architecture.md#decision-records),
  [on-disk layout](../architecture.md#on-disk-layout)). Kyubi sets and
  checks ACLs on its own directories
  ([file permissions](../privacy-and-security.md#file-permissions)).
- **Processes.** The `kyubi` binary uses
  `#![windows_subsystem = "windows"]` in release builds (since
  2026-12-17, [D93](../architecture.md#decision-records)), so it opens
  no console. `main` first attaches the console of the terminal it was
  started from, if any, so that `kyubi logs`, `kyubi config` and a
  refusal print there; started from a menu, it shows a refusal to start
  in a dialog. Both calls are `kyubi-platform`'s. `kyubi-tor` stays a
  console program ([The Tor helper process](#the-tor-helper-process)).

## Tooling, commands and CI

- **Recipes.** The justfile has, since M0: `fmt`, `fmt-check`, `clippy`
  (with `lint-canary`), `deny` (errors only) and `deny-dups`, `test`,
  `verify`, `erasure` (plain `cargo build` of both verified crates) and
  `reuse`, and `ci` runs
  `sweep md-check skills-check reuse fmt-check clippy deny test verify erasure`
  (`sweep` since 2026-12-02). The plan they follow is
  [testing-and-automation.md, Planned just recipes](../testing-and-automation.md#planned-just-recipes):
  `clippy` runs clippy on both workspaces, the canaries and
  `cargo deny check`; `test` runs nextest on both workspaces, insta and
  `cargo test --doc`; `verify` runs `cargo verus verify` with
  `--no-cheating` ([verus.md, Commands](verus.md#commands)); `ci` runs
  `md-check`, `skills-check`, the format check, `clippy`, `test` and
  `verify`. The Rust-specific `fmt` and `fmt-check` bodies are under
  [Formatting](#formatting). Every recipe runs for both workspaces;
  `cargo deny` runs as `cargo deny check` and
  `cargo deny --manifest-path tor/Cargo.toml check`.
- **Edit loop.** `just lint` here; a push for the type check and lints
  ([CI while you work](../testing-and-automation.md#ci-while-you-work));
  one test or build on request
  ([Anything else on CI](../testing-and-automation.md#anything-else-on-ci));
  the whole of CI once, before it reaches master
  ([AGENTS.md, Committing](../../AGENTS.md#committing)). In a build or
  test command, select by filter, not by `-p`:
  `cargo nextest run --workspace -E 'package(kyubi-net)'` and
  `cargo build --workspace --bin <name>` reuse what `just ci` built,
  while `-p` resolves features over that package alone and builds a
  second copy of each dependency whose features differ
  ([testing-and-automation.md, Unit and integration tests](../testing-and-automation.md#3-unit-and-integration-tests)).
  Release builds are the exception: they stay `-p kyubi`.
- **CI** is
  [testing-and-automation.md, CI matrix](../testing-and-automation.md#ci-matrix)
  and [verification.md, CI](../verification.md#ci).
- **Tools** kyubi adopts or not, with its reasons: cargo-vet audits
  `gpui-pre` snapshots and single-publisher crates before a public
  release (D2, Q4); cargo-hack checks the per-module features (D10)
  weekly; cargo-semver-checks is not used, because kyubi publishes no
  library; cargo-msrv is not used, because the toolchain is pinned;
  cargo-about is adopted with the first release build, for the
  third-party notices a GPL-3.0-or-later binary ships (D21);
  cargo-expand is for reading `inventory::submit!` (Q53) and
  `#[derive(Setting)]` expansions, never in CI.

## Done means, and review

**Writing.** Apply the placement test before each new function. Rust
work is done when, for every workspace it touched, the format check,
clippy and rustdoc with `CARGO_BUILD_WARNINGS=deny`, nextest plus
`cargo test --doc`, and `cargo deny check` pass, on Linux and Windows,
in CI's run on the commit (`just ci` runs the same locally). The commit
rules and the extra checks for network, parser, UI, verification and
logging changes are in
[testing-and-automation.md, What an agent runs before committing](../testing-and-automation.md#what-an-agent-runs-before-committing)
and [AGENTS.md, Committing](../../AGENTS.md#committing).

**Reviewing.** Lead with D15 placement, then the skill's agent-defect
checklist. Name the design document and D-record the change implements.
Kyubi's blocking findings: a privacy or security guarantee broken (D6,
D14, D23, the network boundary); a decision outside the verified core
(D15); reused code without its notices or origin record, or GPL-2.0-only
code (D21); a D-record contradicted. Kyubi items for the general
checklist: exhaustive matches on kyubi's enums, `VectorDiff` and network
policies; view tests through `FakeAccount`; dependencies.md updated in
the same commit as a dependency change.

A kyubi finding in the skill's report format:

> [blocking] `crates/kyubi-matrix/src/account.rs:88`. `start` builds its
> client with `matrix_sdk::Client::builder()` and no `.http_client(..)`.
> Cause: the SDK's README pattern, and an `#[expect]` added to silence
> `disallowed_methods`. Consequence: matrix-sdk builds its own reqwest
> client, which ignores the account's network policy, so a `tor` account
> connects directly and reveals its IP address to the homeserver. Fix:
> build through `kyubi_matrix::account::build_client` and remove the
> `#[expect]`. Detector: the clippy canary test.

## Sources

The dated research records behind this file, frozen as of 2026-11-28:

- [rust-language.md](../research/rust-language.md): the language and
  toolchain through 1.100.
- [rust-formatting-style.md](../research/rust-formatting-style.md):
  rustfmt, verusfmt, Tombi, naming.
- [rust-lints.md](../research/rust-lints.md): the lint set and
  `clippy.toml`.
- [rust-libraries.md](../research/rust-libraries.md): crate choices.
- [rust-tooling-testing.md](../research/rust-tooling-testing.md): Cargo,
  tools, tests, CI.
- [rust-practice.md](../research/rust-practice.md): errors, API design,
  async practice.
- [rust-agent-failures.md](../research/rust-agent-failures.md): the
  defects agents write in Rust.
- [verus.md](../research/verus.md): the Verus toolchain and its Windows
  pitfalls.
