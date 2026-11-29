---
name: rust
description: >-
  Write, review and configure Rust in kyubi (Rust 1.100.0, edition 2024,
  GPUI, tokio, matrix-sdk 0.20, a Verus-verified core). Use when writing or
  editing any .rs file, Cargo.toml, rust-toolchain.toml, rustfmt.toml,
  clippy.toml, deny.toml or rust-analyzer.toml; for formatting, naming, lint
  levels and #[expect]; choosing, adding or upgrading a crate, or checking a
  version, feature or API; modern idioms and edition 2024 changes; error
  types, panics and API design; tokio tasks, actors, channels, locks and
  cancellation; unit, property, snapshot, mock-homeserver and fuzz tests;
  tracing logs and redaction; unsafe, secrets, build scripts and supply
  chain; Windows builds (MSVC, link.exe, CRLF); and reviewing or auditing a
  Rust diff. Holds the house style, the default stack and the gotchas that
  stale training knowledge gets wrong. Not for Verus specs and proofs (the
  verus skill), GPUI views and the gpui_tokio bridge (the gpui skill), or
  matrix-sdk behaviour (the matrix-sdk skill).
---

# Rust in kyubi

This skill is a router. You know Rust. What it prevents is code that is
correct Rust and wrong for kyubi (a decision written outside the
verified core, a second HTTP client, an identifier in a log line) and
code written from a memory of the ecosystem that is a year or more out
of date. The depth is in `references/`; load only what the task needs.

## First move: read the project's own conventions

Read, in this order, whatever exists:

1. [AGENTS.md](../../../AGENTS.md) and
   [docs/architecture.md](../../../docs/architecture.md): requirements,
   crate map, glossary, decision records. Use the glossary's terms.
2. The root `Cargo.toml` (`[workspace.lints]`,
   `[workspace.dependencies]`), `rust-toolchain.toml`, `rustfmt.toml`,
   `clippy.toml`, `deny.toml`, and `tor/Cargo.toml` with its own
   `clippy.toml`. [docs/dependencies.md](../../../docs/dependencies.md)
   records every planned crate, version and feature.
3. The design document for the area you touch, and the matching entries
   in [open-questions.md](../../../docs/open-questions.md) and
   `TODO.md`.

**On 2026-11-28 the repository is design-only.** None of the files in
step 2 exists, and no `cargo` or `just` command in this skill runs yet.
Status words, defined here and used throughout:

- **decided**: backed by an accepted D-record in architecture.md (D2,
  D11, D12, D13 and D22 are still proposed; D19 is superseded by D25,
  which keeps its other rules) or one of its boundaries (the one network
  constructor, the pure verified core). Code that breaks one is a defect
  wherever it appears.
- **proposed**: a convention to establish with the first code (TODO.md,
  *Workspace*): the lint block, `clippy.toml`, `rustfmt.toml`, tool
  choices, recipes. Once the files exist they win over this skill; where
  they disagree, fix whichever is wrong in the same commit (AGENTS.md).
- **unchecked**: not read in a primary source. **untested**: not run.
  **inferred**: reasoned from sources rather than read in one. Every
  config block here was checked against the 1.100 documentation and
  source, and none has been run. *Verified* means proved by Verus and
  nothing else.

New and edited code uses current forms even in a file whose surroundings
do not. Leave the rest of the file alone and say what you found.

## The default stack

Versions from the crates.io API on 2026-11-28. Never pin from this
table: pin from what Cargo resolves, and record it in
docs/dependencies.md. Rows are **proposed** unless tagged decided.

| Job | Default | Retired or rejected |
|---|---|---|
| Toolchain | Rust 1.100.0 in `rust-toolchain.toml` with rustfmt and clippy (decided, D1) | the machine's 1.90; 1.100.1 until Verus moves |
| Formatting | rustfmt with a three-line stable `rustfmt.toml`; `cargo verus fmt` (verusfmt 0.7.4) for verified crates; Tombi 1.11.3 for TOML | nightly rustfmt options, `version = "Two"`, any second Rust formatter (genemichaels, prettier-plugin-rust), Taplo, cargo-sort |
| Lints | `[workspace.lints]` with pedantic plus cherry-picked restriction lints, at `warn`, gated by `CARGO_BUILD_WARNINGS=deny` | `-D warnings`, `RUSTFLAGS=-Dwarnings`, per-crate `#![deny]` piles |
| Suppression | `#[expect(lint, reason = "...")]` | `#[allow]` |
| Errors | thiserror 2 in libraries; anyhow 1.0.105 in binaries and at GPUI's `anyhow` boundary | `Box<dyn Error>`, `String` errors, eyre, failure; miette outside the `config check` CLI |
| Async | tokio 1.54.1, one runtime (decided, architecture); tokio-util `CancellationToken` and `TaskTracker`; futures-util | async-std, smol, a second runtime |
| Locks and globals | `std::sync::Mutex`, `LazyLock`, `OnceLock` | parking_lot by reflex, lazy_static, once_cell |
| Time | jiff 1.0.3 (`ZonedDateTime`) | chrono (unmaintained), humantime, `jiff::Zoned` |
| Random | rand 0.10.4 (`RngExt`, `SysRng`) | `thread_rng`, `gen`, `OsRng` |
| Logging | tracing 0.1.44 with written-out event names; tracing-subscriber 0.3.23 in the bin; kyubi's own JSON Lines layer and the core's redactor (D22) | log, env_logger, `println!`, tracing-subscriber's `json` feature |
| Tests | cargo-nextest 0.9.152 plus `cargo test --doc`; proptest 1.12.0; insta 1.49.0; rstest 0.29.0; hand-written fakes (the fake `AccountHandle` boundary is decided); matrix-sdk's `MatrixMockServer` | mocks by default, golden files by hand, `assert_matches` crate |
| Supply chain | cargo-deny 0.22.2; cargo-vet 0.10.3 before a release; `cargo::unused_dependencies` | cargo-audit (duplicate), cargo-udeps, cargo-machete |
| Watch | bacon 3.26.0 (AGPL-3.0, a separately installed tool) | cargo-watch (archived) |

## Route by task

| Read | When the task is |
|---|---|
| [references/style.md](references/style.md) | Formatting, `rustfmt.toml`, verusfmt, imports, naming, module layout, comments, doc comments, `Cargo.toml` layout, editor setup |
| [references/lints.md](references/lints.md) | `[workspace.lints]`, `clippy.toml`, `disallowed-methods`, `#[expect]`, a lint that fires or should, running clippy |
| [references/modern-rust.md](references/modern-rust.md) | Choosing an idiom, edition 2024 semantics, whether an API is stable on 1.100.0, replacing a crate std now covers |
| [references/libraries.md](references/libraries.md) | Choosing a crate for a domain, advisory floors, crates to avoid |
| [references/dependencies.md](references/dependencies.md) | Adding, upgrading or removing a crate; features; pins; `deny.toml`; reading locked source; checking an API exists; recalled API forms |
| [references/errors-and-api.md](references/errors-and-api.md) | Error types, `?`, panics, `expect` messages, signatures, generics, newtypes, conversions, ownership, visibility |
| [references/async.md](references/async.md) | tokio tasks, account actors and their sans-IO step functions, channels, `select!`, intervals, locks across `.await`, blocking work, subprocesses, cancellation, async tests |
| [references/testing.md](references/testing.md) | Writing or running tests of any kind, fixtures, snapshots, mock homeserver, fuzzing, Miri, coverage |
| [references/tooling.md](references/tooling.md) | Cargo features of 1.82 to 1.100, the publish-age cooldown, `[profile.*]`, the planned `just` pipeline, CI, tool installs, build speed, rust-analyzer |
| [references/security.md](references/security.md) | `unsafe`, secrets, the network boundary, egress, untrusted input, build scripts, supply chain |
| [references/logging.md](references/logging.md) | `tracing` spans and events, event names, the JSON Lines layer, `kyubi logs`, `#[instrument]`, levels, the subscriber, panic messages |
| [references/code-review.md](references/code-review.md) | Reviewing a diff or auditing a crate; reporting findings |
| [references/windows.md](references/windows.md) | Building or scripting on Windows: MSVC, the linker, NASM, line endings, shells, paths |

Cross-cutting tasks load several:

- Reviewing: `code-review.md`, then `security.md`, then the topic file
  for what the diff touches.
- The first workspace commit: `style.md`, `lints.md`, `dependencies.md`,
  `tooling.md`, `testing.md`, in that order.
- `kyubi-matrix` or `kyubi-net`: `async.md`, `security.md`,
  `logging.md`, and the matrix-sdk skill.
- Code crossing between GPUI and tokio: `async.md`, and the gpui skill
  with its
  [references/async-and-tokio.md](../gpui/references/async-and-tokio.md).

## Gotchas that apply on every task

1. **Logic goes in the verified core by default** (D15, decided). Before
   writing any function in a shell crate, apply the placement test:
   could it be written over plain data (integers, strings, `Vec`, enums,
   structs) once its inputs were converted? If so, it belongs in
   `kyubi-core`, inside `verus!`, with `ensures` clauses that state its
   real property. The shell only converts inputs, calls the core and
   carries out the answer. Focus targets, layout edits, resolved
   settings, gates, key-share permissions, the account a receipt may go
   from, sort orders, startup delays and notification decisions are all
   core work. Convenience is never an exception; the only exceptions are
   the classes listed in
   [verification.md](../../../docs/verification.md#what-is-never-verified).
   A trivially true or weakened `ensures`, or logic moved out of
   `verus!` to dodge a proof, is a defect: leave the hard proof as an
   open, failing item and say so. Verification reaches as far as Verus
   can express and is never narrowed to save effort (D18, decided):
   synchronous kernels on library types in shell crates are tried as
   verified islands, and every attempt, failed or not, gets an entry in
   [verification-ledger.md](../../../docs/verification-ledger.md) in the
   same commit. Proofs, islands and the ledger: the verus skill.
2. **Async shells are sans-IO** (D18, decided). Keep every `.await`,
   task and timeout in the async code, and write the logic between two
   awaits as a synchronous step function (state and input in, next state
   and actions out) that the core or an island can take over. A decision
   inside an `async fn` is a defect
   ([async.md](references/async.md#account-actors-and-channels)).
3. **The environment is the referee, never recall.** Versions, features,
   lint names, config keys and API shapes come from the pinned
   toolchain's docs, `Cargo.lock` and the locked source, or from the
   crates.io API before code exists
   ([dependencies.md](references/dependencies.md#looking-things-up)).
   Training data is a year or more stale: rand is 0.10 (`RngExt`), jiff
   is 1.0 (`ZonedDateTime`), syn is 3, toml is 1.2, chrono and bincode
   are out. A deprecated API still compiles, so a green build does not
   prove it current.
4. **The toolchain is 1.100.0, not 1.100.1** (D1). Write
   `channel = "1.100.0"` in `rust-toolchain.toml`; `channel = "1.100"`
   resolves to 1.100.1 (2026-11-27). `rust-version = "1.100"` in
   `Cargo.toml` is a minimum. Installing it waits on the user (Q3).
   Return-type notation, `try` blocks, default field values,
   `profile.trim-paths` and `Error::sources` are not stable on 1.100.0
   ([modern-rust.md](references/modern-rust.md#not-stable-on-11000)).
5. **There are two workspaces**, the root and `tor/` (D5). Each needs
   its own cargo invocation (`-m tor/Cargo.toml`), lockfile, lint block
   and `clippy.toml`: clippy uses the first `clippy.toml` it finds and
   never merges. A root `cargo fmt` does not reach `tor/`.
6. **Only `kyubi-net` builds a `reqwest::Client`, and only
   `kyubi_matrix::account::build_client` builds a `matrix_sdk::Client`**
   (decided). `matrix_sdk::Client::builder()` without `.http_client(..)`
   builds its own unproxied client; `Default::default()` builds a
   reqwest client the method list cannot see, which is why the types are
   disallowed too. Never add a third network-constructor site. Key
   sharing and the OS time zone have their own sanctioned sites
   ([lints.md](references/lints.md#where-an-entry-is-allowed)). No
   implicit network configuration (D20, decided): each client gets
   exactly one `Proxy::all` (SOCKS endpoint or the user's URL) or
   `.no_proxy()`, and nothing reads a proxy from the environment or the
   OS ([security.md](references/security.md#the-network-boundary)).
7. **Nothing leaves without review** (D16, decided). Whether a request
   may leave, and by which route, is `kyubi-core::egress`, given the
   network policy, destination class, transport, settings and stage; it
   returns the `EgressPermit` that `kyubi-net` requires. An
   own-homeserver path needs its inventory row. A new third-party host,
   new outgoing content or metadata, or a socket passes the
   [third-party egress review](../../../docs/privacy-and-security.md#third-party-egress-review)
   (off by default, one isolation token per destination over Tor) and
   adds its row.
8. **No identifiers where they do not belong** (AGENTS.md; D23 for local
   names). MXIDs, room IDs, event IDs, homeserver names, tokens and
   message bodies never appear in log lines, panic or error messages, or
   file or keyring names. Fixtures use only synthetic identifiers on
   reserved domains, never ones from a real account.
   `#[tracing::instrument]` records every argument unless told
   otherwise: always `skip_all`. Foreign errors' `Display` can print
   identifiers. Accounts are named by `acct-id`. Nothing that leaves the
   machine names kyubi (D23, accepted): no header or User-Agent (it is
   matrix-sdk's own `matrix-rust-sdk`), device display name, OAuth
   client metadata field, event type or account-data type says `kyubi`,
   while local file, keyring and log names may (matrix-sdk skill, gotcha
   33). Each log event passes a declared `log_events` constant as its
   `name:`, and tests pin the list (D22, proposed). Debug from the
   `kyubi logs` outline, and read a value only by field name and with
   the user's permission for the task
   ([logging.md](references/logging.md#structured-records-d22)).
9. **Default clippy is silent on most agent defects** (proposed).
   `unwrap()`, `let _ = result`, `todo!()` and `print!` are restriction
   lints. The workspace block turns the useful ones on at `warn`, and CI
   fails on warnings through `CARGO_BUILD_WARNINGS=deny` (Cargo 1.97).
   Never `-D warnings`: it invalidates the build cache
   ([lints.md](references/lints.md)).
10. **Suppress with `#[expect(lint, reason = "...")]`** (proposed), on
   the smallest item, with a reason that states a fact.
   `#[expect(clippy::x)]` is checked only under clippy, never by
   `cargo check`.
11. **Workspace lints cannot be overridden in a member manifest,** and
    `forbid` cannot be lowered. So `unsafe_code` is to be `deny`
    workspace-wide (proposed) and `#![forbid(unsafe_code)]` goes at the
    root of crates with no platform call and no `inventory`
    registration. Whether `inventory::submit!` (every feature module and
    `#[derive(Setting)]`) compiles under `forbid` is untested
    ([Q53](../../../docs/open-questions.md#settled-by-a-test-or-prototype);
    [security.md](references/security.md#the-unsafe-policy)).
    `std::env::set_var` is `unsafe` in edition 2024: pass configuration
    explicitly.
12. **Cargo features unify across the graph.** One crate enabling
    reqwest's `system-proxy`, `native-tls` or `cookies`, or jsonschema's
    resolvers, turns it on everywhere. Run
    `cargo tree -e features -i <crate>` before touching features.
13. **rustfmt ignores nightly options on stable with only a warning**
    (`imports_granularity`, `group_imports`, `wrap_comments`) and still
    exits 0, so import grouping is a hand-kept rule. rustfmt does not
    format inside `verus!`; verusfmt does, and its `--edition` defaults
    to 2021 ([style.md](references/style.md)).
14. **Never await a tokio future on GPUI's executor.** It compiles and
    panics with "there is no reactor running". The bridge is in the gpui
    skill's
    [references/async-and-tokio.md](../gpui/references/async-and-tokio.md);
    views reach accounts only through `AccountHandle`.
15. **Never hold a lock guard, `RefCell` borrow or entered span across
    `.await`,** and do not lock inside a `match` scrutinee, whose
    temporaries live for every arm. The std `Mutex` is the default in
    async code; the guard's scope is the bug
    ([async.md](references/async.md#locks)).
16. **Tests are evidence, not obstacles.** Never edit an assertion,
    delete a test, add `#[ignore]` or run `cargo insta accept` to get
    green; that is a separate finding needing a stated reason. nextest
    does not run doctests, so the pipeline runs `cargo test --doc` too
    ([testing.md](references/testing.md)).
17. **Shell scripts on Windows lie about tools and bytes.** Git Bash's
    `/usr/bin/link` shadows MSVC's `link.exe`, PowerShell's
    `Set-Content` writes CRLF into an LF tree, and
    `CARGO_BUILD_WARNINGS=deny cargo ...` is POSIX syntax
    ([windows.md](references/windows.md)).
18. **Licence: GPL-3.0-or-later** (D21, decided). Code from
    GPL-3.0-or-later sources (Zed's GPL crates, theGrid, Huddle) and
    permissive code may be adapted: keep its copyright and licence
    notices and record its origin (crate, commit, path) in a comment at
    the top of what you adapt. AGPL-3.0 code (Rivet) may be reused the
    same way and keeps its AGPL notice. Never GPL-2.0-only.
19. **Inside `verus!`, the Verus subset rules,** not this skill's
    idioms. Whether Verus accepts let chains, if-let guards, `!` in type
    position or `use<..>` is untested, and so is how clippy treats
    `verus!` code
    ([Q56](../../../docs/open-questions.md#settled-by-a-test-or-prototype)).
    `vstd` is edition 2021 while the rest of the graph is 2024; the
    verified crates' edition is
    [Q55](../../../docs/open-questions.md#settled-by-a-test-or-prototype).

## Writing versus reviewing

Writing: apply gotcha 1 before each new function, route by the table,
load the topic files, match the workspace configuration, and leave the
toolchain green in every workspace touched before calling the work done:
the formatter check, clippy and rustdoc with
`CARGO_BUILD_WARNINGS=deny`, nextest plus `cargo test --doc`, and
`cargo deny check`, through `just check` once its recipes exist. Code
with a network call, a cache, a fallback or a subprocess gets a
diagnostic channel ([logging.md](references/logging.md)), or a sentence
saying why not.

Reviewing: run the machines first, then walk the agent-defect checklist
in [code-review.md](references/code-review.md), which leads with D15
placement and weakened tests, then spend attention on correctness,
silent failures, identifier leaks and the network boundary. Report each
finding as severity, symptom, cause, consequence, fix and detector.
